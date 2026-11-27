use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::{
    error::{AppError, AppResult},
    models::{EngineBenchmarkResponse, EngineMetricsResponse},
};

use super::{
    ledger::ShardedLedger,
    wal::{OP_DEPOSIT, OP_SET_BALANCE, OP_TRANSFER, OP_WITHDRAW, WalRecord, WalWriter, replay_wal},
};

#[derive(FromRow)]
struct AccountBalanceRow {
    id: i64,
    balance: i64,
}

/// Lõi xử lý hiệu năng cao kết hợp Sharded RAM Ledger + Binary WAL Group Commit + đối chiếu SQLite.
pub struct CoreEngine {
    pub ledger: ShardedLedger,
    pub wal: WalWriter,
    pub wal_path: PathBuf,
    pub total_tx_processed: AtomicU64,
    pub tx_seq: AtomicU64,
}

impl CoreEngine {
    pub async fn init(pool: &SqlitePool, db_url: &str) -> AppResult<Arc<Self>> {
        let wal_path = resolve_wal_path(db_url);

        let ledger = ShardedLedger::new();
        let mut max_tx_id = 0u64;

        // 1. Replay WAL cũ nếu có (khôi phục lịch sử giao dịch trên RAM)
        if let Ok(replayed) = replay_wal(&wal_path) {
            for rec in &replayed.records {
                max_tx_id = max_tx_id.max(rec.tx_id);
                match rec.op_type {
                    OP_DEPOSIT => ledger.deposit(rec.to_id, rec.amount),
                    OP_WITHDRAW => ledger.withdraw(rec.from_id, rec.amount),
                    OP_TRANSFER => ledger.transfer(rec.from_id, rec.to_id, rec.amount),
                    OP_SET_BALANCE => ledger.set_balance(rec.to_id, rec.amount),
                    _ => {}
                }
            }
            if !replayed.records.is_empty() {
                tracing::info!(
                    "WAL replayed {} valid records from {:?} (corrupt_tail={})",
                    replayed.records.len(),
                    wal_path,
                    replayed.stopped_on_corrupt
                );
            }
        }

        // 2. Đồng bộ số dư chuẩn xác từ SQLite lên Sharded RAM Ledger khi khởi động
        let rows: Vec<AccountBalanceRow> =
            sqlx::query_as("SELECT id, balance FROM accounts ORDER BY id ASC")
                .fetch_all(pool)
                .await?;

        for row in rows {
            ledger.set_balance(row.id as u32, row.balance);
        }

        let wal = WalWriter::spawn(wal_path.clone())
            .map_err(|e| AppError::Internal(format!("Không thể khởi tạo WAL writer: {}", e)))?;

        Ok(Arc::new(Self {
            ledger,
            wal,
            wal_path,
            total_tx_processed: AtomicU64::new(0),
            tx_seq: AtomicU64::new(max_tx_id),
        }))
    }

    pub fn sync_account(&self, account_id: i64, balance: i64) {
        let id = account_id as u32;
        self.ledger.set_balance(id, balance);
        let tx_id = self.tx_seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.wal
            .append(WalRecord::new(tx_id, OP_SET_BALANCE, 0, id, balance));
        self.total_tx_processed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_deposit(&self, account_id: i64, amount: i64) {
        let id = account_id as u32;
        self.ledger.deposit(id, amount);
        let tx_id = self.tx_seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.wal
            .append(WalRecord::new(tx_id, OP_DEPOSIT, 0, id, amount));
        self.total_tx_processed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_withdraw(&self, account_id: i64, amount: i64) {
        let id = account_id as u32;
        self.ledger.withdraw(id, amount);
        let tx_id = self.tx_seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.wal
            .append(WalRecord::new(tx_id, OP_WITHDRAW, id, 0, amount));
        self.total_tx_processed.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_transfer(&self, from_account_id: i64, to_account_id: i64, amount: i64) {
        let from_id = from_account_id as u32;
        let to_id = to_account_id as u32;
        self.ledger.transfer(from_id, to_id, amount);
        let tx_id = self.tx_seq.fetch_add(1, Ordering::Relaxed) + 1;
        self.wal
            .append(WalRecord::new(tx_id, OP_TRANSFER, from_id, to_id, amount));
        self.total_tx_processed.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn metrics(&self, pool: &SqlitePool) -> AppResult<EngineMetricsResponse> {
        let total_sqlite_balance: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(balance), 0) FROM accounts")
                .fetch_one(pool)
                .await?;

        let (accounts_in_ram, total_ram_balance) = self.ledger.snapshot_totals();
        let last_flush_ms = self.wal.stats.last_flush_us.load(Ordering::Relaxed) as f64 / 1000.0;

        Ok(EngineMetricsResponse {
            shards: self.ledger.num_shards(),
            accounts_in_ram,
            total_ram_balance,
            total_sqlite_balance,
            ram_sqlite_consistent: total_ram_balance == total_sqlite_balance,
            total_tx_processed: self.total_tx_processed.load(Ordering::Relaxed),
            wal_records_written: self.wal.stats.records_written.load(Ordering::Relaxed),
            wal_file_bytes: self.wal.stats.file_bytes.load(Ordering::Relaxed),
            last_flush_ms,
            wal_path: self.wal_path.display().to_string(),
        })
    }

    /// Chạy benchmark trên các shard cô lập (không ảnh hưởng dữ liệu khách hàng thật).
    pub fn run_benchmark(&self, raw_tx_count: u64) -> EngineBenchmarkResponse {
        let tx_count = raw_tx_count.clamp(1_000, 10_000_000);
        let shards = self.ledger.num_shards();
        let bench_ledger = ShardedLedger::for_benchmark(shards, 16, 1_000_000_000);
        bench_ledger.warmup_bench_pool();
        let (_, sum_before) = bench_ledger.snapshot_totals();

        let start = Instant::now();
        bench_ledger.run_parallel_benchmark(tx_count);
        let elapsed_secs = start.elapsed().as_secs_f64();

        let (_, sum_after) = bench_ledger.snapshot_totals();
        let elapsed_ms = (elapsed_secs * 1000.0).max(0.001);
        let ms_per_1m_tx = elapsed_ms * 1_000_000.0 / (tx_count as f64);
        let tps = (tx_count as f64) / elapsed_secs.max(1e-9);

        EngineBenchmarkResponse {
            tx_count,
            shards,
            elapsed_ms,
            ms_per_1m_tx,
            tps,
            conserved: sum_before == sum_after,
            target_under_5ms: ms_per_1m_tx < 5.0,
        }
    }
}

fn resolve_wal_path(db_url: &str) -> PathBuf {
    if db_url == "sqlite::memory:" || db_url.contains(":memory:") {
        std::env::temp_dir().join(format!("core_bank_wal_{}.wal", Uuid::new_v4()))
    } else {
        let clean = db_url.strip_prefix("sqlite://").or_else(|| db_url.strip_prefix("sqlite:")).unwrap_or(db_url);
        let p = Path::new(clean);
        match p.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join("ledger.wal"),
            _ => PathBuf::from("ledger.wal"),
        }
    }
}
