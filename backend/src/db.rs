use std::{str::FromStr, sync::Arc, time::Duration};

use sqlx::{
    FromRow, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use tokio::sync::{Mutex, broadcast};

use crate::{
    auth::hash_password, engine::CoreEngine, error::AppResult, models::NotificationEvent,
};

/// State chia sẻ cho toàn bộ Axum router (Phase 4).
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub engine: Arc<CoreEngine>,
    pub audit_lock: Arc<Mutex<()>>,
    pub notifier: broadcast::Sender<NotificationEvent>,
}

/// Khởi tạo DB, chạy migration an toàn, seed dữ liệu + RBAC, và khởi động Sharded RAM/WAL CoreEngine.
pub async fn init_state(db_url: &str) -> AppResult<AppState> {
    let pool = init_db(db_url).await?;
    let engine = CoreEngine::init(&pool, db_url).await?;
    let (notifier, _) = broadcast::channel(256);
    Ok(AppState {
        pool,
        engine,
        audit_lock: Arc::new(Mutex::new(())),
        notifier,
    })
}

/// Khởi tạo kết nối SQLite, chạy migration tạo bảng và seed dữ liệu mẫu (idempotent).
pub async fn init_db(db_url: &str) -> AppResult<SqlitePool> {
    let is_memory = db_url == "sqlite::memory:" || db_url.contains(":memory:");

    let mut options = SqliteConnectOptions::from_str(db_url)?
        .create_if_missing(true)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

    if !is_memory {
        options = options.journal_mode(SqliteJournalMode::Wal);
    }

    let max_conns = if is_memory { 1 } else { 5 };
    let pool = SqlitePoolOptions::new()
        .max_connections(max_conns)
        .connect_with(options)
        .await?;

    migrate(&pool).await?;
    seed_if_empty(&pool).await?;
    seed_rbac_if_empty(&pool).await?;
    seed_wave2_if_empty(&pool).await?;
    seed_wave3_if_empty(&pool).await?;

    Ok(pool)
}

#[derive(FromRow)]
struct TableColumnInfo {
    name: String,
}

async fn migrate(pool: &SqlitePool) -> AppResult<()> {
    let schema_statements = [
        r#"
        CREATE TABLE IF NOT EXISTS branches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            code TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            address TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS customers (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            customer_code TEXT NOT NULL UNIQUE,
            full_name TEXT NOT NULL,
            phone TEXT NOT NULL,
            national_id TEXT NOT NULL,
            branch_id INTEGER NOT NULL REFERENCES branches(id),
            kyc_status TEXT NOT NULL DEFAULT 'VERIFIED',
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            full_name TEXT NOT NULL,
            role TEXT NOT NULL,
            branch_id INTEGER NOT NULL REFERENCES branches(id),
            customer_id INTEGER REFERENCES customers(id),
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS sessions (
            token TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS system_config (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            business_date TEXT NOT NULL,
            min_balance INTEGER NOT NULL,
            maker_checker_threshold INTEGER NOT NULL,
            penalty_rate_bps INTEGER NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_number TEXT NOT NULL UNIQUE,
            customer_id INTEGER NOT NULL REFERENCES customers(id),
            branch_id INTEGER NOT NULL REFERENCES branches(id),
            account_type TEXT NOT NULL DEFAULT 'CHECKING',
            balance INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'ACTIVE',
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS account_entries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id INTEGER NOT NULL REFERENCES accounts(id),
            direction TEXT NOT NULL,
            amount INTEGER NOT NULL,
            balance_after INTEGER NOT NULL,
            description TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS transfers (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            from_account_id INTEGER NOT NULL REFERENCES accounts(id),
            to_account_id INTEGER NOT NULL REFERENCES accounts(id),
            amount INTEGER NOT NULL,
            description TEXT NOT NULL,
            idempotency_key TEXT NOT NULL UNIQUE,
            response_json TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS savings_deposits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            deposit_code TEXT NOT NULL UNIQUE,
            customer_id INTEGER NOT NULL REFERENCES customers(id),
            source_account_id INTEGER NOT NULL REFERENCES accounts(id),
            principal INTEGER NOT NULL,
            term_months INTEGER NOT NULL,
            annual_rate_bps INTEGER NOT NULL,
            accrued_interest INTEGER NOT NULL DEFAULT 0,
            days_elapsed INTEGER NOT NULL DEFAULT 0,
            start_date TEXT NOT NULL,
            maturity_date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'ACTIVE',
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS loans (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            loan_code TEXT NOT NULL UNIQUE,
            customer_id INTEGER NOT NULL REFERENCES customers(id),
            disbursement_account_id INTEGER NOT NULL REFERENCES accounts(id),
            principal INTEGER NOT NULL,
            annual_rate_bps INTEGER NOT NULL,
            term_months INTEGER NOT NULL,
            method TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'PENDING',
            outstanding_principal INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS loan_schedules (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            loan_id INTEGER NOT NULL REFERENCES loans(id),
            installment_no INTEGER NOT NULL,
            due_date TEXT NOT NULL,
            principal_due INTEGER NOT NULL,
            interest_due INTEGER NOT NULL,
            penalty_due INTEGER NOT NULL DEFAULT 0,
            paid_amount INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'PENDING'
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS approval_requests (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            request_type TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            summary TEXT NOT NULL,
            amount INTEGER NOT NULL,
            status TEXT NOT NULL DEFAULT 'PENDING',
            maker_id INTEGER NOT NULL REFERENCES users(id),
            checker_id INTEGER REFERENCES users(id),
            reject_reason TEXT,
            created_at TEXT NOT NULL,
            decided_at TEXT
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS gl_accounts (
            code TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            account_type TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS gl_journals (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            reference TEXT NOT NULL,
            description TEXT NOT NULL,
            business_date TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS gl_lines (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            journal_id INTEGER NOT NULL REFERENCES gl_journals(id),
            gl_code TEXT NOT NULL REFERENCES gl_accounts(code),
            debit INTEGER NOT NULL DEFAULT 0,
            credit INTEGER NOT NULL DEFAULT 0
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS audit_logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            actor_id INTEGER,
            actor_username TEXT NOT NULL,
            action TEXT NOT NULL,
            target_type TEXT NOT NULL,
            target_id TEXT NOT NULL,
            ip_address TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            prev_hash TEXT NOT NULL,
            entry_hash TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS permissions (
            code TEXT PRIMARY KEY,
            group_name TEXT NOT NULL,
            description TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS role_permissions (
            role TEXT NOT NULL,
            permission_code TEXT NOT NULL,
            PRIMARY KEY (role, permission_code)
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS user_permissions (
            user_id INTEGER NOT NULL,
            permission_code TEXT NOT NULL,
            granted INTEGER NOT NULL,
            PRIMARY KEY (user_id, permission_code)
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS fx_rates (
            code TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            buy_rate INTEGER NOT NULL,
            sell_rate INTEGER NOT NULL,
            updated_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS fx_trades (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            customer_id INTEGER NOT NULL,
            from_account_id INTEGER NOT NULL,
            to_account_id INTEGER NOT NULL,
            from_currency TEXT NOT NULL,
            to_currency TEXT NOT NULL,
            from_amount INTEGER NOT NULL,
            to_amount INTEGER NOT NULL,
            rate_used INTEGER NOT NULL,
            spread_vnd INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS fee_schedules (
            code TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            flat_fee INTEGER NOT NULL,
            rate_bps INTEGER NOT NULL,
            min_fee INTEGER NOT NULL,
            max_fee INTEGER NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS transaction_limits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            tier TEXT NOT NULL,
            channel TEXT NOT NULL,
            per_tx_limit INTEGER NOT NULL,
            daily_limit INTEGER NOT NULL,
            UNIQUE(tier, channel)
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS otp_challenges (
            id TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL,
            purpose TEXT NOT NULL,
            amount INTEGER NOT NULL,
            code TEXT NOT NULL,
            verified INTEGER NOT NULL DEFAULT 0,
            expires_at TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS cards (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            card_number TEXT NOT NULL UNIQUE,
            card_type TEXT NOT NULL,
            account_id INTEGER NOT NULL REFERENCES accounts(id),
            customer_id INTEGER NOT NULL REFERENCES customers(id),
            credit_limit INTEGER NOT NULL DEFAULT 0,
            credit_used INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'ACTIVE',
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS card_transactions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            card_id INTEGER NOT NULL REFERENCES cards(id),
            amount INTEGER NOT NULL,
            merchant TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS standing_orders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            from_account_id INTEGER NOT NULL REFERENCES accounts(id),
            to_account_number TEXT NOT NULL,
            amount INTEGER NOT NULL,
            frequency_days INTEGER NOT NULL,
            next_run_date TEXT NOT NULL,
            description TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'ACTIVE',
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS bill_payments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id INTEGER NOT NULL REFERENCES accounts(id),
            provider TEXT NOT NULL,
            bill_code TEXT NOT NULL,
            amount INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS payroll_batches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_account_id INTEGER NOT NULL REFERENCES accounts(id),
            batch_name TEXT NOT NULL,
            total_count INTEGER NOT NULL,
            total_amount INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS blacklist_entries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            entry_type TEXT NOT NULL,
            value TEXT NOT NULL,
            reason TEXT NOT NULL,
            created_at TEXT NOT NULL,
            UNIQUE(entry_type, value)
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS aml_alerts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id INTEGER NOT NULL REFERENCES accounts(id),
            rule_code TEXT NOT NULL,
            severity TEXT NOT NULL,
            amount INTEGER NOT NULL,
            details TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'OPEN',
            reviewed_by INTEGER,
            note TEXT,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS notifications (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL REFERENCES users(id),
            title TEXT NOT NULL,
            message TEXT NOT NULL,
            is_read INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        );
        "#,
    ];

    for sql in schema_statements {
        sqlx::query(sql).execute(pool).await?;
    }

    // Safe migrations cho các cột bổ sung ở Wave 1, 2, 3
    ensure_column(pool, "users", "is_active", "INTEGER NOT NULL DEFAULT 1").await?;
    ensure_column(pool, "users", "failed_login_attempts", "INTEGER NOT NULL DEFAULT 0").await?;
    ensure_column(pool, "users", "locked_until", "TEXT").await?;
    ensure_column(pool, "accounts", "currency", "TEXT NOT NULL DEFAULT 'VND'").await?;
    ensure_column(pool, "accounts", "overdraft_limit", "INTEGER NOT NULL DEFAULT 0").await?;
    ensure_column(pool, "customers", "tier", "TEXT NOT NULL DEFAULT 'STANDARD'").await?;
    ensure_column(pool, "loans", "debt_group", "INTEGER NOT NULL DEFAULT 1").await?;
    ensure_column(pool, "loans", "overdue_days", "INTEGER NOT NULL DEFAULT 0").await?;
    ensure_column(pool, "loans", "provision_amount", "INTEGER NOT NULL DEFAULT 0").await?;

    Ok(())
}

async fn ensure_column(pool: &SqlitePool, table: &str, column: &str, def: &str) -> AppResult<()> {
    let pragma = format!("PRAGMA table_info({})", table);
    let cols: Vec<TableColumnInfo> = sqlx::query_as(&pragma).fetch_all(pool).await?;
    if !cols.iter().any(|c| c.name == column) {
        let alter = format!("ALTER TABLE {} ADD COLUMN {} {}", table, column, def);
        sqlx::query(&alter).execute(pool).await?;
    }
    Ok(())
}

/// Seed dữ liệu demo nếu bảng `branches` đang trống (đảm bảo chạy lại nhiều lần không trùng lặp).
async fn seed_if_empty(pool: &SqlitePool) -> AppResult<()> {
    let branch_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM branches")
        .fetch_one(pool)
        .await?;

    if branch_count > 0 {
        return Ok(());
    }

    let now = "2026-11-27T08:00:00Z";
    let bdate = "2026-11-27";

    let mut tx = pool.begin().await?;

    // 1. Branches
    sqlx::query("INSERT INTO branches (id, code, name, address, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(1_i64)
        .bind("HN01")
        .bind("Chi nhánh Hà Nội")
        .bind("198 Trần Quang Khải, Hoàn Kiếm, Hà Nội")
        .bind(now)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO branches (id, code, name, address, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(2_i64)
        .bind("HCM01")
        .bind("Chi nhánh TP.HCM")
        .bind("67 Nguyễn Huệ, Quận 1, TP.HCM")
        .bind(now)
        .execute(&mut *tx)
        .await?;

    // 2. System config
    sqlx::query(
        "INSERT INTO system_config (id, business_date, min_balance, maker_checker_threshold, penalty_rate_bps) VALUES (1, ?, ?, ?, ?)",
    )
    .bind(bdate)
    .bind(50_000_i64)
    .bind(20_000_000_i64)
    .bind(500_i64)
    .execute(&mut *tx)
    .await?;

    // 3. Customers
    sqlx::query(
        "INSERT INTO customers (id, customer_code, full_name, phone, national_id, branch_id, kyc_status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(1_i64)
    .bind("CUS-0001")
    .bind("Nguyễn Văn An")
    .bind("0901234567")
    .bind("001090012345")
    .bind(1_i64)
    .bind("VERIFIED")
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO customers (id, customer_code, full_name, phone, national_id, branch_id, kyc_status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(2_i64)
    .bind("CUS-0002")
    .bind("Trần Thị Bình")
    .bind("0912345678")
    .bind("079192054321")
    .bind(2_i64)
    .bind("VERIFIED")
    .bind(now)
    .execute(&mut *tx)
    .await?;

    // 4. Users (tất cả mật khẩu demo: "123456")
    let demo_users: [(&str, &str, &str, i64, Option<i64>); 5] = [
        ("admin", "Quản trị viên Hệ thống", "ADMIN", 1, None),
        ("maker", "Nguyễn Minh Giao Dịch", "MAKER", 1, None),
        ("checker", "Lê Thị Kiểm Soát", "CHECKER", 1, None),
        ("an.nguyen", "Nguyễn Văn An", "CUSTOMER", 1, Some(1)),
        ("binh.tran", "Trần Thị Bình", "CUSTOMER", 2, Some(2)),
    ];

    for (username, full_name, role, branch_id, customer_id) in demo_users {
        let pw_hash = hash_password("123456");
        sqlx::query(
            "INSERT INTO users (username, password_hash, full_name, role, branch_id, customer_id, is_active, created_at) VALUES (?, ?, ?, ?, ?, ?, 1, ?)",
        )
        .bind(username)
        .bind(pw_hash)
        .bind(full_name)
        .bind(role)
        .bind(branch_id)
        .bind(customer_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    // 5. Checking Accounts
    sqlx::query(
        "INSERT INTO accounts (id, account_number, customer_id, branch_id, account_type, balance, status, created_at) VALUES (?, ?, ?, ?, 'CHECKING', ?, 'ACTIVE', ?)",
    )
    .bind(1_i64)
    .bind("100001")
    .bind(1_i64)
    .bind(1_i64)
    .bind(50_000_000_i64)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO accounts (id, account_number, customer_id, branch_id, account_type, balance, status, created_at) VALUES (?, ?, ?, ?, 'CHECKING', ?, 'ACTIVE', ?)",
    )
    .bind(2_i64)
    .bind("100002")
    .bind(2_i64)
    .bind(2_i64)
    .bind(20_000_000_i64)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    // 6. Opening Account Entries
    sqlx::query(
        "INSERT INTO account_entries (account_id, direction, amount, balance_after, description, created_at) VALUES (?, 'CREDIT', ?, ?, ?, ?)",
    )
    .bind(1_i64)
    .bind(50_000_000_i64)
    .bind(50_000_000_i64)
    .bind("Số dư đầu kỳ tài khoản thanh toán")
    .bind(now)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO account_entries (account_id, direction, amount, balance_after, description, created_at) VALUES (?, 'CREDIT', ?, ?, ?, ?)",
    )
    .bind(2_i64)
    .bind(20_000_000_i64)
    .bind(20_000_000_i64)
    .bind("Số dư đầu kỳ tài khoản thanh toán")
    .bind(now)
    .execute(&mut *tx)
    .await?;

    // 7. Seed 1 active savings deposit for Nguyễn Văn An (10_000_000 VND, 12 months, 650 bps)
    sqlx::query(
        r#"
        INSERT INTO savings_deposits
            (id, deposit_code, customer_id, source_account_id, principal, term_months, annual_rate_bps, accrued_interest, days_elapsed, start_date, maturity_date, status, created_at)
        VALUES
            (1, 'SAV-0001', 1, 1, 10000000, 12, 650, 0, 0, ?, '2027-11-27', 'ACTIVE', ?)
        "#,
    )
    .bind(bdate)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    // 8. GL Chart of Accounts
    let gl_accounts = [
        ("1000", "Tiền mặt tại quỹ", "ASSET"),
        ("1200", "Dư nợ cho vay KH", "ASSET"),
        ("2000", "Tiền gửi thanh toán KH", "LIABILITY"),
        ("2100", "Tiền gửi tiết kiệm", "LIABILITY"),
        ("3000", "Vốn chủ sở hữu", "EQUITY"),
        ("4000", "Thu nhập lãi cho vay", "INCOME"),
        ("4100", "Thu nhập phí phạt", "INCOME"),
        ("5000", "Chi phí lãi tiền gửi", "EXPENSE"),
    ];
    for (code, name, acc_type) in gl_accounts {
        sqlx::query("INSERT INTO gl_accounts (code, name, account_type) VALUES (?, ?, ?)")
            .bind(code)
            .bind(name)
            .bind(acc_type)
            .execute(&mut *tx)
            .await?;
    }

    // 9. Opening GL Journals
    let j1_id: i64 = sqlx::query_scalar(
        "INSERT INTO gl_journals (reference, description, business_date, created_at) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind("OPEN-001")
    .bind("Khởi tạo vốn điều lệ và số dư tiền gửi thanh toán đầu kỳ")
    .bind(bdate)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    for (code, dr, cr) in [
        ("1000", 570_000_000_i64, 0_i64),
        ("3000", 0_i64, 500_000_000_i64),
        ("2000", 0_i64, 70_000_000_i64),
    ] {
        sqlx::query("INSERT INTO gl_lines (journal_id, gl_code, debit, credit) VALUES (?, ?, ?, ?)")
            .bind(j1_id)
            .bind(code)
            .bind(dr)
            .bind(cr)
            .execute(&mut *tx)
            .await?;
    }

    let j2_id: i64 = sqlx::query_scalar(
        "INSERT INTO gl_journals (reference, description, business_date, created_at) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind("OPEN-002")
    .bind("Khởi tạo sổ tiết kiệm đầu kỳ SAV-0001")
    .bind(bdate)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    for (code, dr, cr) in [
        ("1000", 10_000_000_i64, 0_i64),
        ("2100", 0_i64, 10_000_000_i64),
    ] {
        sqlx::query("INSERT INTO gl_lines (journal_id, gl_code, debit, credit) VALUES (?, ?, ?, ?)")
            .bind(j2_id)
            .bind(code)
            .bind(dr)
            .bind(cr)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Seed 18 quyền RBAC chi tiết và phân quyền mặc định theo vai trò (idempotent).
async fn seed_rbac_if_empty(pool: &SqlitePool) -> AppResult<()> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM permissions")
        .fetch_one(pool)
        .await?;
    if count > 0 {
        return Ok(());
    }

    let perms = [
        ("dashboard.read", "Hệ thống", "Xem tổng quan và chỉ số vận hành"),
        ("branches.manage", "Hệ thống", "Quản lý chi nhánh ngân hàng"),
        ("eod.run", "Hệ thống", "Chạy xử lý cuối ngày (EOD)"),
        ("config.manage", "Hệ thống", "Cấu hình tham số hệ thống"),
        ("engine.benchmark", "Hệ thống", "Chạy benchmark và giám sát RAM/WAL engine"),
        ("customers.manage", "Khách hàng", "Tạo và quản lý hồ sơ khách hàng"),
        ("customers.kyc", "Khách hàng", "Cập nhật trạng thái xác thực KYC"),
        ("accounts.read", "Tài khoản & Giao dịch", "Xem danh sách tài khoản và sao kê"),
        ("accounts.deposit", "Tài khoản & Giao dịch", "Nộp tiền mặt tại quầy"),
        ("accounts.withdraw", "Tài khoản & Giao dịch", "Rút tiền mặt tại quầy"),
        ("transfers.create", "Tài khoản & Giao dịch", "Thực hiện chuyển khoản nội bộ"),
        ("savings.manage", "Sản phẩm", "Mở và tất toán sổ tiết kiệm"),
        ("loans.manage", "Sản phẩm", "Tạo khoản vay, yêu cầu giải ngân và trả nợ"),
        ("approvals.decide", "Kiểm soát", "Phê duyệt hoặc từ chối lệnh Maker–Checker"),
        ("gl.read", "Kế toán", "Xem sổ cái kép và bảng cân đối thử"),
        ("audit.read", "Bảo mật & Kiểm toán", "Xem nhật ký kiểm toán bất biến"),
        ("audit.verify", "Bảo mật & Kiểm toán", "Xác minh toàn vẹn chuỗi hash SHA-256"),
        ("staff.manage", "Bảo mật & Kiểm toán", "Quản lý nhân viên và phân quyền RBAC"),
    ];

    let mut tx = pool.begin().await?;

    for (code, group_name, desc) in perms {
        sqlx::query("INSERT INTO permissions (code, group_name, description) VALUES (?, ?, ?)")
            .bind(code)
            .bind(group_name)
            .bind(desc)
            .execute(&mut *tx)
            .await?;
    }

    // ADMIN: tất cả 18 quyền
    for (code, _, _) in perms {
        sqlx::query("INSERT INTO role_permissions (role, permission_code) VALUES ('ADMIN', ?)")
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }

    // MAKER
    for code in [
        "dashboard.read",
        "customers.manage",
        "customers.kyc",
        "accounts.read",
        "accounts.deposit",
        "accounts.withdraw",
        "transfers.create",
        "savings.manage",
        "loans.manage",
        "gl.read",
        "eod.run",
        "audit.read",
    ] {
        sqlx::query("INSERT INTO role_permissions (role, permission_code) VALUES ('MAKER', ?)")
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }

    // CHECKER
    for code in [
        "dashboard.read",
        "customers.kyc",
        "accounts.read",
        "accounts.deposit",
        "accounts.withdraw",
        "transfers.create",
        "approvals.decide",
        "gl.read",
        "eod.run",
        "audit.read",
        "audit.verify",
    ] {
        sqlx::query("INSERT INTO role_permissions (role, permission_code) VALUES ('CHECKER', ?)")
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }

    // CUSTOMER
    for code in [
        "accounts.read",
        "transfers.create",
        "savings.manage",
        "loans.manage",
    ] {
        sqlx::query("INSERT INTO role_permissions (role, permission_code) VALUES ('CUSTOMER', ?)")
            .bind(code)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Seed dữ liệu Wave 2 (FX rates, biểu phí, hạn mức, GL 4200/5200/4300) idempotent bằng INSERT OR IGNORE.
async fn seed_wave2_if_empty(pool: &SqlitePool) -> AppResult<()> {
    let now = "2026-11-27T08:00:00Z";
    let mut tx = pool.begin().await?;

    for (code, name, buy, sell) in [
        ("VND", "Việt Nam Đồng", 1_i64, 1_i64),
        ("USD", "Đô la Mỹ", 25_200_i64, 25_500_i64),
        ("EUR", "Euro", 27_200_i64, 27_600_i64),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO fx_rates (code, name, buy_rate, sell_rate, updated_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(code)
        .bind(name)
        .bind(buy)
        .bind(sell)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    for (code, name, flat, bps, min_f, max_f) in [
        ("TRANSFER_INTERNAL", "Phí chuyển khoản nội bộ", 0_i64, 0_i64, 0_i64, 0_i64),
        ("MONTHLY_MAINTENANCE", "Phí duy trì tài khoản hàng tháng", 11_000_i64, 0_i64, 11_000_i64, 11_000_i64),
        ("WITHDRAW_COUNTER", "Phí rút tiền mặt tại quầy", 0_i64, 0_i64, 0_i64, 0_i64),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO fee_schedules (code, name, flat_fee, rate_bps, min_fee, max_fee) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(code)
        .bind(name)
        .bind(flat)
        .bind(bps)
        .bind(min_f)
        .bind(max_f)
        .execute(&mut *tx)
        .await?;
    }

    for (tier, channel, per_tx, daily) in [
        ("STANDARD", "IB", 100_000_000_i64, 300_000_000_i64),
        ("STANDARD", "COUNTER", 500_000_000_i64, 1_000_000_000_i64),
        ("GOLD", "IB", 300_000_000_i64, 1_000_000_000_i64),
        ("GOLD", "COUNTER", 1_000_000_000_i64, 3_000_000_000_i64),
        ("VIP", "IB", 1_000_000_000_i64, 5_000_000_000_i64),
        ("VIP", "COUNTER", 2_000_000_000_i64, 10_000_000_000_i64),
    ] {
        sqlx::query(
            "INSERT OR IGNORE INTO transaction_limits (tier, channel, per_tx_limit, daily_limit) VALUES (?, ?, ?, ?)",
        )
        .bind(tier)
        .bind(channel)
        .bind(per_tx)
        .bind(daily)
        .execute(&mut *tx)
        .await?;
    }

    for (code, name, acc_type) in [
        ("4200", "Thu nhập chênh lệch tỷ giá", "INCOME"),
        ("5200", "Chi phí chênh lệch tỷ giá", "EXPENSE"),
        ("4300", "Thu nhập phí dịch vụ", "INCOME"),
    ] {
        sqlx::query("INSERT OR IGNORE INTO gl_accounts (code, name, account_type) VALUES (?, ?, ?)")
            .bind(code)
            .bind(name)
            .bind(acc_type)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Seed GL accounts bổ sung cho Wave 3 (Thẻ tín dụng & Dự phòng rủi ro tín dụng).
async fn seed_wave3_if_empty(pool: &SqlitePool) -> AppResult<()> {
    for (code, name, acc_type) in [
        ("1210", "Dư nợ thẻ tín dụng", "ASSET"),
        ("5100", "Chi phí dự phòng rủi ro tín dụng", "EXPENSE"),
        ("2200", "Quỹ dự phòng rủi ro tín dụng", "LIABILITY"),
    ] {
        sqlx::query("INSERT OR IGNORE INTO gl_accounts (code, name, account_type) VALUES (?, ?, ?)")
            .bind(code)
            .bind(name)
            .bind(acc_type)
            .execute(pool)
            .await?;
    }
    Ok(())
}
