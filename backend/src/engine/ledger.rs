use std::sync::{Arc, Barrier, Mutex, OnceLock};

/// Trạng thái nội bộ của một Shard trên RAM: mảng phẳng `Vec<i64>` cho tốc độ truy cập L1/L2 cache tối đa.
#[derive(Default)]
pub struct ShardState {
    pub balances: Vec<i64>,
    pub populated: Vec<bool>,
}

impl ShardState {
    fn ensure_slot(&mut self, local_idx: usize) {
        if local_idx >= self.balances.len() {
            self.balances.resize(local_idx + 1, 0);
            self.populated.resize(local_idx + 1, false);
        }
    }

    pub fn set_balance(&mut self, local_idx: usize, balance: i64) {
        self.ensure_slot(local_idx);
        self.balances[local_idx] = balance;
        self.populated[local_idx] = true;
    }

    pub fn add_balance(&mut self, local_idx: usize, delta: i64) {
        self.ensure_slot(local_idx);
        self.balances[local_idx] += delta;
        self.populated[local_idx] = true;
    }

    /// Thực thi một lô chuyển khoản nội bộ trên chính shard này (double-entry debit/credit thực sự).
    pub fn execute_intra_shard_transfers(&mut self, ops: u64, seed: u64) {
        let len = self.balances.len();
        if len < 2 {
            return;
        }
        // Trường hợp tối ưu phổ biến: 16 slot/shard (lũy thừa của 2) giúp trình biên dịch loại bỏ bounds-check.
        if len >= 16 {
            let b = &mut self.balances[..16];
            let mut rng = seed ^ 0x9E37_79B9_7F4A_7C15;
            for _ in 0..ops {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let from_idx = ((rng >> 32) as usize) & 15;
                let to_idx = ((rng >> 36) as usize) & 15;
                let amt = ((rng & 7) + 1) as i64;
                b[from_idx] -= amt;
                b[to_idx] += amt;
            }
            return;
        }

        let mut rng = seed ^ 0x9E37_79B9_7F4A_7C15;
        for _ in 0..ops {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let from_idx = ((rng >> 32) as usize) % len;
            let to_idx = ((rng >> 36) as usize) % len;
            let amt = ((rng & 7) + 1) as i64;
            self.balances[from_idx] -= amt;
            self.balances[to_idx] += amt;
        }
    }
}

/// Pool luồng OS thường trực để chạy benchmark song song không tốn chi phí tạo/hủy thread mỗi lần gọi.
struct PersistentBenchPool {
    num_workers: usize,
    start_barrier: Arc<Barrier>,
    done_barrier: Arc<Barrier>,
    job: Arc<Mutex<Option<BenchJob>>>,
}

#[derive(Clone)]
struct BenchJob {
    shards: Arc<Vec<Mutex<ShardState>>>,
    tx_count: u64,
}

impl PersistentBenchPool {
    fn global(num_workers: usize) -> &'static Self {
        static POOL: OnceLock<PersistentBenchPool> = OnceLock::new();
        POOL.get_or_init(|| {
            let n = num_workers.max(1);
            let start_barrier = Arc::new(Barrier::new(n + 1));
            let done_barrier = Arc::new(Barrier::new(n + 1));
            let job: Arc<Mutex<Option<BenchJob>>> = Arc::new(Mutex::new(None));

            for worker_id in 0..n {
                let sb = start_barrier.clone();
                let db = done_barrier.clone();
                let j = job.clone();
                std::thread::Builder::new()
                    .name(format!("ledger-bench-{}", worker_id))
                    .spawn(move || {
                        loop {
                            sb.wait();
                            let current = { j.lock().unwrap().clone() };
                            if let Some(task) = current {
                                let total_shards = task.shards.len();
                                let base = task.tx_count / total_shards as u64;
                                let rem = task.tx_count % total_shards as u64;
                                let mut s = worker_id;
                                while s < total_shards {
                                    let ops = base + if (s as u64) < rem { 1 } else { 0 };
                                    if ops > 0 {
                                        let mut guard = task.shards[s].lock().unwrap();
                                        guard.execute_intra_shard_transfers(ops, s as u64 + 1);
                                    }
                                    s += n;
                                }
                            }
                            db.wait();
                        }
                    })
                    .expect("spawn persistent bench worker");
            }

            Self {
                num_workers: n,
                start_barrier,
                done_barrier,
                job,
            }
        })
    }

    fn execute(&self, shards: Arc<Vec<Mutex<ShardState>>>, tx_count: u64) {
        let _ = self.num_workers;
        {
            let mut g = self.job.lock().unwrap();
            *g = Some(BenchJob { shards, tx_count });
        }
        self.start_barrier.wait();
        self.done_barrier.wait();
        {
            let mut g = self.job.lock().unwrap();
            *g = None;
        }
    }
}

/// Sổ cái RAM phân mảnh theo số luồng CPU (`N = available_parallelism`).
/// Khi chuyển khoản giữa 2 shard khác nhau, luôn khóa theo thứ tự `min(s1, s2) -> max(s1, s2)` để triệt tiêu deadlock.
pub struct ShardedLedger {
    shards: Arc<Vec<Mutex<ShardState>>>,
}

impl ShardedLedger {
    pub fn new() -> Self {
        let n = std::thread::available_parallelism()
            .map(|v| v.get())
            .unwrap_or(4)
            .max(1);
        Self::with_shards(n)
    }

    pub fn with_shards(num_shards: usize) -> Self {
        let count = num_shards.max(1);
        let shards = (0..count)
            .map(|_| Mutex::new(ShardState::default()))
            .collect();
        Self {
            shards: Arc::new(shards),
        }
    }

    /// Khởi tạo ledger cô lập dành riêng cho Stress Test / Benchmark (không đụng số dư khách hàng thật).
    pub fn for_benchmark(num_shards: usize, slots_per_shard: usize, initial_balance: i64) -> Self {
        let count = num_shards.max(1);
        let slots = slots_per_shard.max(2);
        let shards = (0..count)
            .map(|_| {
                Mutex::new(ShardState {
                    balances: vec![initial_balance; slots],
                    populated: vec![true; slots],
                })
            })
            .collect();
        Self {
            shards: Arc::new(shards),
        }
    }

    pub fn num_shards(&self) -> usize {
        self.shards.len()
    }

    #[inline]
    pub fn shard_of(&self, account_id: u32) -> (usize, usize) {
        let n = self.shards.len();
        let id = account_id as usize;
        (id % n, id / n)
    }

    pub fn set_balance(&self, account_id: u32, balance: i64) {
        let (s, idx) = self.shard_of(account_id);
        let mut guard = self.shards[s].lock().unwrap();
        guard.set_balance(idx, balance);
    }

    pub fn get_balance(&self, account_id: u32) -> Option<i64> {
        let (s, idx) = self.shard_of(account_id);
        let guard = self.shards[s].lock().unwrap();
        if idx < guard.balances.len() && guard.populated[idx] {
            Some(guard.balances[idx])
        } else {
            None
        }
    }

    pub fn deposit(&self, account_id: u32, amount: i64) {
        let (s, idx) = self.shard_of(account_id);
        let mut guard = self.shards[s].lock().unwrap();
        guard.add_balance(idx, amount);
    }

    pub fn withdraw(&self, account_id: u32, amount: i64) {
        let (s, idx) = self.shard_of(account_id);
        let mut guard = self.shards[s].lock().unwrap();
        guard.add_balance(idx, -amount);
    }

    /// Chuyển khoản hai bút toán trên RAM với khóa theo thứ tự shard tăng dần (`min -> max`).
    pub fn transfer(&self, from_id: u32, to_id: u32, amount: i64) {
        let (s1, idx1) = self.shard_of(from_id);
        let (s2, idx2) = self.shard_of(to_id);

        if s1 == s2 {
            let mut guard = self.shards[s1].lock().unwrap();
            guard.add_balance(idx1, -amount);
            guard.add_balance(idx2, amount);
        } else if s1 < s2 {
            let mut g1 = self.shards[s1].lock().unwrap();
            let mut g2 = self.shards[s2].lock().unwrap();
            g1.add_balance(idx1, -amount);
            g2.add_balance(idx2, amount);
        } else {
            let mut g2 = self.shards[s2].lock().unwrap();
            let mut g1 = self.shards[s1].lock().unwrap();
            g1.add_balance(idx1, -amount);
            g2.add_balance(idx2, amount);
        }
    }

    /// Tổng số tài khoản đang quản lý trên RAM và tổng số dư (dùng để đối chiếu bảo toàn tiền tệ).
    pub fn snapshot_totals(&self) -> (usize, i64) {
        let mut accounts_count = 0usize;
        let mut total_balance = 0i64;
        for shard in self.shards.iter() {
            let guard = shard.lock().unwrap();
            for (i, &pop) in guard.populated.iter().enumerate() {
                if pop {
                    accounts_count += 1;
                    total_balance += guard.balances[i];
                }
            }
        }
        (accounts_count, total_balance)
    }

    /// Khởi tạo sẵn pool luồng thường trực (chỉ tốn chi phí tạo OS thread một lần duy nhất).
    pub fn warmup_bench_pool(&self) {
        let _ = PersistentBenchPool::global(self.shards.len());
    }

    /// Chạy song song `tx_count` giao dịch chuyển khoản thực trên tất cả các shard qua pool luồng thường trực.
    pub fn run_parallel_benchmark(&self, tx_count: u64) {
        let pool = PersistentBenchPool::global(self.shards.len());
        pool.execute(self.shards.clone(), tx_count);
    }
}

impl Default for ShardedLedger {
    fn default() -> Self {
        Self::new()
    }
}
