use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Executor, Row};
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

const TARGET_TX_PER_DAY: f64 = 1_000_000_000.0;
const SECONDS_PER_DAY: f64 = 86_400.0;
const TARGET_TPS: f64 = TARGET_TX_PER_DAY / SECONDS_PER_DAY; // ~11,574.07 TPS

const NUM_SQL_ACCOUNTS: usize = 1_000;
const NUM_MEM_ACCOUNTS: usize = 100_000;
const INIT_BALANCE: i64 = 1_000_000_000; // 1 tỷ VND / tài khoản

const RING_CAP: usize = 1 << 20; // 1,048,576 slots (~32 MB)
const RING_MASK: usize = RING_CAP - 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct LedgerEntry {
    tx_id: u64,
    from: u32,
    to: u32,
    amount: i64,
}

impl Default for LedgerEntry {
    fn default() -> Self {
        Self {
            tx_id: 0,
            from: 0,
            to: 0,
            amount: 0,
        }
    }
}

struct TierReport {
    name: &'static str,
    tx_count: u64,
    elapsed_secs: f64,
    conserved: bool,
}

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(b as char);
    }
    out
}

fn cleanup_db(base: &PathBuf) {
    let _ = std::fs::remove_file(base);
    let _ = std::fs::remove_file(format!("{}-wal", base.display()));
    let _ = std::fs::remove_file(format!("{}-shm", base.display()));
}

async fn setup_sqlite_db(db_path: &PathBuf) -> sqlx::SqlitePool {
    cleanup_db(db_path);
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .expect("Không thể mở temp SQLite DB");

    pool.execute(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA busy_timeout = 5000;
        CREATE TABLE accounts (
            id INTEGER PRIMARY KEY,
            balance INTEGER NOT NULL
        );
        CREATE TABLE transfers (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            from_id INTEGER NOT NULL,
            to_id INTEGER NOT NULL,
            amount INTEGER NOT NULL
        );
        ",
    )
    .await
    .expect("Lỗi tạo schema benchmark");

    let mut tx = pool.begin().await.unwrap();
    for id in 0..NUM_SQL_ACCOUNTS as i64 {
        sqlx::query("INSERT INTO accounts (id, balance) VALUES (?, ?)")
            .bind(id)
            .bind(INIT_BALANCE)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    pool
}

async fn sum_sqlite_balances(pool: &sqlx::SqlitePool) -> i128 {
    let row = sqlx::query("SELECT CAST(SUM(balance) AS TEXT) AS total FROM accounts")
        .fetch_one(pool)
        .await
        .unwrap();
    let total_str: String = row.get("total");
    total_str.parse::<i128>().unwrap()
}

async fn run_tier1_sqlite_per_tx(pool: &sqlx::SqlitePool) -> TierReport {
    pool.execute("PRAGMA synchronous = FULL;").await.unwrap();
    let expected_sum = (NUM_SQL_ACCOUNTS as i128) * (INIT_BALANCE as i128);

    const MAX_TX: u64 = 2_000;
    let start = Instant::now();
    let mut done: u64 = 0;
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;

    for i in 0..MAX_TX {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let from = ((seed >> 16) as usize % NUM_SQL_ACCOUNTS) as i64;
        let to = ((from as usize + 1 + ((seed >> 32) as usize % (NUM_SQL_ACCOUNTS - 1)))
            % NUM_SQL_ACCOUNTS) as i64;
        let amount = ((i % 500) + 1) as i64 * 1_000;

        let mut tx = pool.begin().await.unwrap();
        let res = sqlx::query(
            "UPDATE accounts SET balance = balance - ? WHERE id = ? AND balance >= ?",
        )
        .bind(amount)
        .bind(from)
        .bind(amount)
        .execute(&mut *tx)
        .await
        .unwrap();

        if res.rows_affected() == 1 {
            sqlx::query("UPDATE accounts SET balance = balance + ? WHERE id = ?")
                .bind(amount)
                .bind(to)
                .execute(&mut *tx)
                .await
                .unwrap();

            sqlx::query("INSERT INTO transfers (from_id, to_id, amount) VALUES (?, ?, ?)")
                .bind(from)
                .bind(to)
                .bind(amount)
                .execute(&mut *tx)
                .await
                .unwrap();
        }

        tx.commit().await.unwrap();
        done += 1;

        if i >= 199 && start.elapsed().as_secs_f64() >= 8.0 {
            break;
        }
    }

    let elapsed_secs = start.elapsed().as_secs_f64();
    let actual_sum = sum_sqlite_balances(pool).await;

    TierReport {
        name: "Tier 1: SQLite 1-Tx/GD (sync=FULL)",
        tx_count: done,
        elapsed_secs,
        conserved: actual_sum == expected_sum,
    }
}

async fn run_tier2_sqlite_group_commit(pool: &sqlx::SqlitePool) -> TierReport {
    pool.execute("PRAGMA synchronous = NORMAL; PRAGMA cache_size = -64000;")
        .await
        .unwrap();
    let expected_sum = (NUM_SQL_ACCOUNTS as i128) * (INIT_BALANCE as i128);

    const TOTAL_TX: u64 = 100_000;
    const BATCH_SIZE: u64 = 2_000;

    let start = Instant::now();
    let mut seed: u64 = 0x1234_5678_9ABC_DEF0;
    let mut done: u64 = 0;

    while done < TOTAL_TX {
        let end = (done + BATCH_SIZE).min(TOTAL_TX);
        let mut tx = pool.begin().await.unwrap();

        for i in done..end {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let from = ((seed >> 16) as usize % NUM_SQL_ACCOUNTS) as i64;
            let to = ((from as usize + 1 + ((seed >> 32) as usize % (NUM_SQL_ACCOUNTS - 1)))
                % NUM_SQL_ACCOUNTS) as i64;
            let amount = ((i % 500) + 1) as i64 * 1_000;

            let res = sqlx::query(
                "UPDATE accounts SET balance = balance - ? WHERE id = ? AND balance >= ?",
            )
            .bind(amount)
            .bind(from)
            .bind(amount)
            .execute(&mut *tx)
            .await
            .unwrap();

            if res.rows_affected() == 1 {
                sqlx::query("UPDATE accounts SET balance = balance + ? WHERE id = ?")
                    .bind(amount)
                    .bind(to)
                    .execute(&mut *tx)
                    .await
                    .unwrap();

                sqlx::query("INSERT INTO transfers (from_id, to_id, amount) VALUES (?, ?, ?)")
                    .bind(from)
                    .bind(to)
                    .bind(amount)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
        }

        tx.commit().await.unwrap();
        done = end;
    }

    let elapsed_secs = start.elapsed().as_secs_f64();
    let actual_sum = sum_sqlite_balances(pool).await;

    TierReport {
        name: "Tier 2: SQLite WAL + Group Commit",
        tx_count: done,
        elapsed_secs,
        conserved: actual_sum == expected_sum,
    }
}

#[inline(always)]
fn run_in_memory_shard(
    accounts: &mut [i64],
    ring: &mut [LedgerEntry],
    tx_count: u64,
    mut seed: u64,
) {
    let len = accounts.len();
    for i in 0..tx_count {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let from = ((seed >> 16) as usize) % len;
        let to = (from + 1 + (((seed >> 36) as usize) % (len - 1))) % len;
        let amount = ((i & 511) as i64 + 1) * 1_000;

        if accounts[from] >= amount {
            accounts[from] -= amount;
            accounts[to] += amount;
            let slot = (i as usize) & RING_MASK;
            ring[slot] = LedgerEntry {
                tx_id: i,
                from: from as u32,
                to: to as u32,
                amount,
            };
        }
    }
}

fn run_tier3_single_core_memory() -> TierReport {
    let mut accounts = vec![INIT_BALANCE; NUM_MEM_ACCOUNTS];
    let mut ring = vec![LedgerEntry::default(); RING_CAP];
    let expected_sum: i128 = (NUM_MEM_ACCOUNTS as i128) * (INIT_BALANCE as i128);

    const TOTAL_TX: u64 = 10_000_000;
    let start = Instant::now();
    run_in_memory_shard(&mut accounts, &mut ring, TOTAL_TX, 0xCAFE_BABE_1337_0001);
    black_box(&ring);
    let elapsed_secs = start.elapsed().as_secs_f64();

    let actual_sum: i128 = accounts.iter().map(|&b| b as i128).sum();

    TierReport {
        name: "Tier 3: Rust 1-Core Flat Ledger",
        tx_count: TOTAL_TX,
        elapsed_secs,
        conserved: actual_sum == expected_sum,
    }
}

fn run_tier4_multicore_sharded() -> (TierReport, usize) {
    let num_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let tx_per_core: u64 = 10_000_000;
    let total_tx = tx_per_core * (num_cores as u64);

    let per_shard = (NUM_MEM_ACCOUNTS / num_cores).max(64);
    let total_accounts = per_shard * num_cores;
    let mut accounts = vec![INIT_BALANCE; total_accounts];
    let expected_sum: i128 = (total_accounts as i128) * (INIT_BALANCE as i128);

    let mut rings: Vec<Vec<LedgerEntry>> = (0..num_cores)
        .map(|_| vec![LedgerEntry::default(); RING_CAP])
        .collect();

    let start = Instant::now();
    std::thread::scope(|scope| {
        let mut acct_chunks = accounts.chunks_mut(per_shard);
        for (shard_id, ring) in rings.iter_mut().enumerate() {
            let chunk = acct_chunks.next().unwrap();
            let seed = 0xDEAD_BEEF_0000_0001u64.wrapping_add((shard_id as u64) * 997);
            scope.spawn(move || {
                run_in_memory_shard(chunk, ring, tx_per_core, seed);
                black_box(ring);
            });
        }
    });
    let elapsed_secs = start.elapsed().as_secs_f64();

    let actual_sum: i128 = accounts.iter().map(|&b| b as i128).sum();

    (
        TierReport {
            name: "Tier 4: Rust Sharded Multi-Core",
            tx_count: total_tx,
            elapsed_secs,
            conserved: actual_sum == expected_sum,
        },
        num_cores,
    )
}

fn print_report(r: &TierReport) {
    let tps = (r.tx_count as f64) / r.elapsed_secs.max(1e-9);
    let projected_per_day = (tps * SECONDS_PER_DAY) as u64;
    let verdict = if tps >= TARGET_TPS {
        "DAT (>= 1 ty)"
    } else {
        "CHUA DAT"
    };
    let conserved_str = if r.conserved { "0 VND (OK)" } else { "LECH!" };

    println!(
        "{:<35} | {:>11} | {:>9.2} ms | {:>12} | {:>16} | {:<13} | {}",
        r.name,
        fmt_num(r.tx_count),
        r.elapsed_secs * 1000.0,
        fmt_num(tps as u64),
        fmt_num(projected_per_day),
        verdict,
        conserved_str
    );
}

#[tokio::main]
async fn main() {
    println!("========================================================================================================================");
    println!("  HARDCORE BENCHMARK: MUC TIEU 1.000.000.000 GIAO DICH / NGAY (~11.574 TPS lien tuc 24/24)");
    println!("========================================================================================================================");

    let db_path = std::env::temp_dir().join("core_bank_bench_1b.db");
    let pool = setup_sqlite_db(&db_path).await;

    let t1 = run_tier1_sqlite_per_tx(&pool).await;
    let t2 = run_tier2_sqlite_group_commit(&pool).await;
    pool.close().await;
    cleanup_db(&db_path);

    let t3 = run_tier3_single_core_memory();
    let (t4, cores) = run_tier4_multicore_sharded();

    println!(
        "\nCPU phat hien: {} luong (threads) | Muc tieu toi thieu: {} TPS\n",
        cores,
        fmt_num(TARGET_TPS as u64)
    );
    println!(
        "{:<35} | {:>11} | {:>12} | {:>12} | {:>16} | {:<13} | {}",
        "Kien truc", "So GD test", "Thoi gian", "TPS do duoc", "Du phong / ngay", "Ket luan", "That thoat"
    );
    println!("{}", "-".repeat(120));
    print_report(&t1);
    print_report(&t2);
    print_report(&t3);
    print_report(&t4);
    println!("{}", "-".repeat(120));
}
