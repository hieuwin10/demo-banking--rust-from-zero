use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use core_bank_backend::{
    build_router,
    db::{AppState, init_state},
    engine::{
        ledger::ShardedLedger,
        wal::{OP_DEPOSIT, OP_TRANSFER, WalRecord, WalWriter, replay_wal},
    },
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn setup_app() -> Router {
    let state = init_state("sqlite::memory:")
        .await
        .expect("Failed to initialize in-memory DB");
    build_router(state)
}

async fn setup_app_with_state() -> (Router, AppState) {
    let state = init_state("sqlite::memory:")
        .await
        .expect("Failed to initialize in-memory DB");
    let app = build_router(state.clone());
    (app, state)
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("Authorization", format!("Bearer {}", t));
    }
    let req = if let Some(b) = body {
        builder = builder.header("Content-Type", "application/json");
        builder.body(Body::from(b.to_string())).unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let response = app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json_val: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json_val)
}

async fn login_as(app: &Router, username: &str) -> String {
    let (status, body) = send_json(
        app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": username, "password": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login failed for {}: {:?}", username, body);
    body["token"].as_str().unwrap().to_string()
}

async fn assert_gl_balanced(app: &Router, token: &str) {
    let (status, tb) = send_json(app, Method::GET, "/api/gl/trial-balance", Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    let dr = tb["grand_total_debit"].as_i64().unwrap();
    let cr = tb["grand_total_credit"].as_i64().unwrap();
    assert_eq!(dr, cr, "GL unbalanced: DR={} CR={}", dr, cr);
    assert_eq!(tb["is_balanced"].as_bool(), Some(true));
}

#[tokio::test]
async fn test_health_and_auth_flow() {
    let app = setup_app().await;

    let (status, body) = send_json(&app, Method::GET, "/api/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);

    // Wrong password
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "admin", "password": "wrong" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let token = login_as(&app, "an.nguyen").await;
    let (status, me) = send_json(&app, Method::GET, "/api/auth/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["username"], "an.nguyen");
    assert_eq!(me["role"], "CUSTOMER");

    let (status, _) = send_json(&app, Method::POST, "/api/auth/logout", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);

    // Token invalidated after logout
    let (status, _) = send_json(&app, Method::GET, "/api/auth/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_transfer_insufficient_funds_and_idempotency_replay() {
    let app = setup_app().await;
    let an_token = login_as(&app, "an.nguyen").await;
    let admin_token = login_as(&app, "admin").await;

    // Customer cannot transfer from someone else's account (100002 -> 100001)
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100002",
            "to_account_number": "100001",
            "amount": 100_000,
            "idempotency_key": "unauth-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Insufficient funds (must keep min_balance = 50_000, so 50_000_000 fails)
    let (status, err) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 50_000_000,
            "idempotency_key": "too-much-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "err={:?}", err);

    // Valid transfer with idempotency key
    let (status, trf1) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_000_000,
            "description": "Trả tiền cà phê",
            "idempotency_key": "idem-key-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "trf1={:?}", trf1);
    assert_eq!(trf1["status"], "COMPLETED");
    assert_eq!(trf1["from_balance"], 49_000_000);
    assert_eq!(trf1["to_balance"], 21_000_000);
    assert_eq!(trf1["idempotent_replay"], false);

    // Replay same idempotency_key -> must NOT deduct again
    let (status, trf2) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_000_000,
            "idempotency_key": "idem-key-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(trf2["idempotent_replay"], true);
    assert_eq!(trf2["from_balance"], 49_000_000);
    assert_eq!(trf2["to_balance"], 21_000_000);
    assert_eq!(trf2["transfer_id"], trf1["transfer_id"]);

    // Verify account entries include Vietnamese words
    let (status, entries) =
        send_json(&app, Method::GET, "/api/accounts/1/entries", Some(&an_token), None).await;
    assert_eq!(status, StatusCode::OK);
    let first_entry = &entries.as_array().unwrap()[0];
    assert_eq!(first_entry["direction"], "DEBIT");
    assert_eq!(first_entry["amount"], 1_000_000);
    assert_eq!(first_entry["amount_words"], "một triệu đồng");

    assert_gl_balanced(&app, &admin_token).await;
}

#[tokio::test]
async fn test_maker_checker_4_eyes_and_large_withdrawal() {
    let app = setup_app().await;
    let maker_token = login_as(&app, "maker").await;
    let checker_token = login_as(&app, "checker").await;
    let admin_token = login_as(&app, "admin").await;

    // Maker withdraws 25_000_000 (>= 20_000_000 threshold) -> PENDING_APPROVAL
    let (status, w_res) = send_json(
        &app,
        Method::POST,
        "/api/accounts/1/withdraw",
        Some(&maker_token),
        Some(json!({ "amount": 25_000_000, "description": "Rút tiền mặt lớn" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "w_res={:?}", w_res);
    assert_eq!(w_res["status"], "PENDING_APPROVAL");
    let approval_id = w_res["approval_id"].as_i64().unwrap();

    // Verify balance is NOT deducted yet
    let (_, accs) = send_json(&app, Method::GET, "/api/accounts", Some(&maker_token), None).await;
    assert_eq!(accs[0]["balance"], 50_000_000);

    // Maker cannot approve their own request (even RBAC blocks MAKER, and 4-eyes also blocks self-approval)
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/approvals/{}/approve", approval_id),
        Some(&maker_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Also test 4-eyes when ADMIN creates a loan disbursement request and tries to approve own request
    let (status, loan) = send_json(
        &app,
        Method::POST,
        "/api/loans",
        Some(&admin_token),
        Some(json!({
            "customer_id": 1,
            "disbursement_account_id": 1,
            "principal": 5_000_000,
            "annual_rate_bps": 1200,
            "term_months": 3,
            "method": "FLAT"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let loan_id = loan["id"].as_i64().unwrap();

    let (status, disb_req) = send_json(
        &app,
        Method::POST,
        &format!("/api/loans/{}/request-disbursement", loan_id),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let admin_approval_id = disb_req["approval_id"].as_i64().unwrap();

    // ADMIN trying to approve own request -> 403 4-eyes violation!
    let (status, err) = send_json(
        &app,
        Method::POST,
        &format!("/api/approvals/{}/approve", admin_approval_id),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "4-eyes err={:?}", err);

    // Checker approves Maker's large withdrawal
    let (status, apr) = send_json(
        &app,
        Method::POST,
        &format!("/api/approvals/{}/approve", approval_id),
        Some(&checker_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "apr={:?}", apr);
    assert_eq!(apr["status"], "APPROVED");

    // Balance now decreased to 25_000_000
    let (_, accs) = send_json(&app, Method::GET, "/api/accounts", Some(&checker_token), None).await;
    assert_eq!(accs[0]["balance"], 25_000_000);
    assert_eq!(accs[0]["balance_words"], "hai mươi lăm triệu đồng");

    // Checker rejects ADMIN's loan disbursement
    let (status, rej) = send_json(
        &app,
        Method::POST,
        &format!("/api/approvals/{}/reject", admin_approval_id),
        Some(&checker_token),
        Some(json!({ "reason": "Bổ sung hồ sơ thu nhập" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rej["status"], "REJECTED");
    assert_eq!(rej["reject_reason"], "Bổ sung hồ sơ thu nhập");

    assert_gl_balanced(&app, &admin_token).await;
}

#[tokio::test]
async fn test_eod_savings_interest_and_close() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Seeded SAV-0001: 10_000_000 at 650 bps
    // 30 days accrued = 10_000_000 * 650 * 30 / 10000 / 365 = 53_424
    let (status, eod) = send_json(
        &app,
        Method::POST,
        "/api/system/eod",
        Some(&admin_token),
        Some(json!({ "days": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "eod={:?}", eod);
    assert_eq!(eod["business_date"], "2026-12-27");
    assert_eq!(eod["savings_updated"], 1);
    assert_eq!(eod["total_interest_accrued"], 53_424);

    assert_gl_balanced(&app, &admin_token).await;

    // Close SAV-0001 -> credits 10_053_424 to account 100001 (50_000_000 + 10_053_424)
    let (status, closed) = send_json(
        &app,
        Method::POST,
        "/api/savings/1/close",
        Some(&an_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "closed={:?}", closed);
    assert_eq!(closed["status"], "CLOSED");
    assert_eq!(closed["accrued_interest"], 53_424);

    let (_, accs) = send_json(&app, Method::GET, "/api/accounts", Some(&an_token), None).await;
    assert_eq!(accs[0]["balance"], 60_053_424);

    assert_gl_balanced(&app, &admin_token).await;
}

#[tokio::test]
async fn test_loan_schedule_exact_principal_sum_overdue_and_repay() {
    let app = setup_app().await;
    let maker_token = login_as(&app, "maker").await;
    let checker_token = login_as(&app, "checker").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Principal 10_000_000 over 3 months (10_000_000 % 3 == 1 -> last installment absorbs remainder)
    let (status, loan) = send_json(
        &app,
        Method::POST,
        "/api/loans",
        Some(&an_token),
        Some(json!({
            "customer_id": 1,
            "disbursement_account_id": 1,
            "principal": 10_000_000,
            "annual_rate_bps": 1200,
            "term_months": 3,
            "method": "DECLINING"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "loan={:?}", loan);
    let loan_id = loan["id"].as_i64().unwrap();

    // Request disbursement by maker, approve by checker
    let (status, req_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/loans/{}/request-disbursement", loan_id),
        Some(&maker_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let approval_id = req_res["approval_id"].as_i64().unwrap();

    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/approvals/{}/approve", approval_id),
        Some(&checker_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Check schedule sum(principal_due) == 10_000_000
    let (status, sched) = send_json(
        &app,
        Method::GET,
        &format!("/api/loans/{}/schedule", loan_id),
        Some(&an_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = sched.as_array().unwrap();
    assert_eq!(items.len(), 3);
    let sum_principal: i64 = items.iter().map(|i| i["principal_due"].as_i64().unwrap()).sum();
    assert_eq!(sum_principal, 10_000_000);
    assert_eq!(items[0]["principal_due"], 3_333_333);
    assert_eq!(items[2]["principal_due"], 3_333_334);

    // Advance EOD +35 days so installment #1 (due 2026-12-27 < 2027-01-01) becomes OVERDUE with penalty
    let (status, eod) = send_json(
        &app,
        Method::POST,
        "/api/system/eod",
        Some(&maker_token),
        Some(json!({ "days": 35 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(eod["overdue_installments"], 1);

    // Repay all 3 installments
    for idx in 1..=3 {
        let (status, rep) = send_json(
            &app,
            Method::POST,
            &format!("/api/loans/{}/repay", loan_id),
            Some(&an_token),
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "repay #{}: {:?}", idx, rep);
        assert_eq!(rep["installment_no"], idx);
        if idx < 3 {
            assert_eq!(rep["loan_status"], "ACTIVE");
        } else {
            assert_eq!(rep["loan_status"], "PAID_OFF");
            assert_eq!(rep["outstanding_principal"], 0);
        }
    }

    assert_gl_balanced(&app, &checker_token).await;

    // Verify journals endpoint returns non-empty list and every journal balances
    let (status, journals) =
        send_json(&app, Method::GET, "/api/gl/journals", Some(&checker_token), None).await;
    assert_eq!(status, StatusCode::OK);
    for j in journals.as_array().unwrap() {
        let lines = j["lines"].as_array().unwrap();
        let dr: i64 = lines.iter().map(|l| l["debit"].as_i64().unwrap()).sum();
        let cr: i64 = lines.iter().map(|l| l["credit"].as_i64().unwrap()).sum();
        assert_eq!(dr, cr, "journal {:?} unbalanced", j["reference"]);
    }
}

#[tokio::test]
async fn test_wave1_sharded_ledger_benchmark_and_metrics() {
    let (app, state) = setup_app_with_state().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Transfer 1_000_000 VND so RAM ledger + SQLite stay synced
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_000_000,
            "idempotency_key": "wave1-ram-sync-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, metrics) =
        send_json(&app, Method::GET, "/api/engine/metrics", Some(&admin_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(metrics["ram_sqlite_consistent"], true);
    assert_eq!(metrics["total_ram_balance"], 70_000_000);
    assert_eq!(metrics["total_sqlite_balance"], 70_000_000);

    // Run 1_000_000 real double-entry transfers on isolated benchmark shards
    let (status, bench) = send_json(
        &app,
        Method::POST,
        "/api/engine/benchmark",
        Some(&admin_token),
        Some(json!({ "tx_count": 1_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bench["tx_count"], 1_000_000);
    assert_eq!(bench["conserved"], true);
    println!("Wave 1 1M tx benchmark result: {}", bench);
    #[cfg(not(debug_assertions))]
    assert_eq!(bench["target_under_5ms"], true, "Expected < 5ms in release: {}", bench);

    // Live customer balances in RAM must remain untouched
    assert_eq!(state.engine.ledger.get_balance(1), Some(49_000_000));
    assert_eq!(state.engine.ledger.get_balance(2), Some(21_000_000));
}

#[tokio::test]
async fn test_wave1_wal_write_replay_and_crc32_tamper() {
    let wal_path = std::env::temp_dir().join(format!("test_wal_{}.wal", std::process::id()));
    let _ = std::fs::remove_file(&wal_path);

    let writer = WalWriter::spawn(wal_path.clone()).expect("spawn wal writer");
    writer.append(WalRecord::new(1, OP_DEPOSIT, 0, 1, 50_000_000));
    writer.append(WalRecord::new(2, OP_DEPOSIT, 0, 2, 20_000_000));
    writer.append(WalRecord::new(3, OP_TRANSFER, 1, 2, 5_000_000));
    writer.flush().await;

    let res = replay_wal(&wal_path).expect("replay wal");
    assert_eq!(res.records.len(), 3);
    assert!(!res.stopped_on_corrupt);
    assert_eq!(res.valid_bytes, 96);

    let recovered = ShardedLedger::new();
    for r in &res.records {
        match r.op_type {
            OP_DEPOSIT => recovered.deposit(r.to_id, r.amount),
            OP_TRANSFER => recovered.transfer(r.from_id, r.to_id, r.amount),
            _ => {}
        }
    }
    assert_eq!(recovered.get_balance(1), Some(45_000_000));
    assert_eq!(recovered.get_balance(2), Some(25_000_000));

    // Corrupt byte inside 3rd record and append truncated tail
    let mut bytes = std::fs::read(&wal_path).unwrap();
    bytes[70] ^= 0xFF;
    bytes.extend_from_slice(&[1, 2, 3, 4, 5]);
    std::fs::write(&wal_path, bytes).unwrap();

    let tampered = replay_wal(&wal_path).expect("replay tampered wal");
    assert_eq!(tampered.records.len(), 2);
    assert!(tampered.stopped_on_corrupt);
    assert_eq!(tampered.valid_bytes, 64);

    let _ = std::fs::remove_file(&wal_path);
}

#[tokio::test]
async fn test_wave1_audit_hash_chain_and_tamper_detection() {
    let (app, state) = setup_app_with_state().await;
    let admin_token = login_as(&app, "admin").await;
    let maker_token = login_as(&app, "maker").await;

    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/accounts/1/deposit",
        Some(&maker_token),
        Some(json!({ "amount": 500_000, "description": "Test audit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, logs) = send_json(
        &app,
        Method::GET,
        "/api/audit-logs?limit=20",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(logs.as_array().unwrap().len() >= 3);

    let (status, verify_ok) =
        send_json(&app, Method::GET, "/api/audit-logs/verify", Some(&admin_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verify_ok["valid"], true);
    assert_eq!(verify_ok["broken_at_id"], Value::Null);

    // Direct SQL tamper on record #2
    sqlx::query("UPDATE audit_logs SET payload_json = '{\"tampered\":true}' WHERE id = 2")
        .execute(&state.pool)
        .await
        .unwrap();

    let (status, verify_bad) =
        send_json(&app, Method::GET, "/api/audit-logs/verify", Some(&admin_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(verify_bad["valid"], false);
    assert_eq!(verify_bad["broken_at_id"], 2);
}

#[tokio::test]
async fn test_wave1_rbac_revoke_and_deactivate_user() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let maker_token = login_as(&app, "maker").await;

    // Confirm MAKER initially has accounts.deposit
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/accounts/1/deposit",
        Some(&maker_token),
        Some(json!({ "amount": 100_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Revoke accounts.deposit from MAKER role
    let (_, maker_perms) = send_json(
        &app,
        Method::GET,
        "/api/admin/roles/MAKER/permissions",
        Some(&admin_token),
        None,
    )
    .await;
    let updated_perms: Vec<String> = maker_perms["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .filter(|p| p != "accounts.deposit")
        .collect();

    let (status, _) = send_json(
        &app,
        Method::PUT,
        "/api/admin/roles/MAKER/permissions",
        Some(&admin_token),
        Some(json!({ "permissions": updated_perms })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Now MAKER deposit must fail with 403 Forbidden
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/accounts/1/deposit",
        Some(&maker_token),
        Some(json!({ "amount": 100_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Create new staff teller2, login, then disable -> 401
    let (status, created_staff) = send_json(
        &app,
        Method::POST,
        "/api/admin/staff",
        Some(&admin_token),
        Some(json!({
            "username": "teller2",
            "password": "123456",
            "full_name": "Nguyễn Văn Giao Dịch 2",
            "role": "MAKER",
            "branch_id": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let teller2_id = created_staff["id"].as_i64().unwrap();
    let teller2_token = login_as(&app, "teller2").await;

    let (status, patched) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/admin/staff/{}", teller2_id),
        Some(&admin_token),
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patched["is_active"], false);

    // Existing token must return 401
    let (status, _) =
        send_json(&app, Method::GET, "/api/auth/me", Some(&teller2_token), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Re-login must also return 401
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "teller2", "password": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_wave2_fx_exchange_and_gl_balanced() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Open USD checking account for Nguyễn Văn An (customer_id = 1)
    let (status, usd_acc) = send_json(
        &app,
        Method::POST,
        "/api/accounts",
        Some(&admin_token),
        Some(json!({
            "customer_id": 1,
            "currency": "USD",
            "initial_deposit": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "usd_acc={:?}", usd_acc);
    assert_eq!(usd_acc["currency"], "USD");
    let usd_acc_id = usd_acc["id"].as_i64().unwrap();

    // FX Exchange: 5_100_000 VND -> 200 USD (sell_rate=25500, buy_rate=25200, spread=60_000)
    let (status, trade) = send_json(
        &app,
        Method::POST,
        "/api/fx/exchange",
        Some(&an_token),
        Some(json!({
            "from_account_id": 1,
            "to_account_id": usd_acc_id,
            "from_amount": 5_100_000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "trade={:?}", trade);
    assert_eq!(trade["to_amount"], 200);
    assert_eq!(trade["spread_vnd"], 60_000);

    let (status, trades) = send_json(&app, Method::GET, "/api/fx/trades", Some(&an_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(trades.as_array().unwrap().len(), 1);

    assert_gl_balanced(&app, &admin_token).await;

    let (_, tb) = send_json(&app, Method::GET, "/api/gl/trial-balance", Some(&admin_token), None).await;
    let gl_4200 = tb["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["code"] == "4200")
        .unwrap();
    assert_eq!(gl_4200["balance"], 60_000);

    let (_, metrics) = send_json(&app, Method::GET, "/api/engine/metrics", Some(&admin_token), None).await;
    assert_eq!(metrics["ram_sqlite_consistent"], true);
}

#[tokio::test]
async fn test_wave2_fees_tiers_and_daily_limit() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Configure TRANSFER_INTERNAL flat fee = 10_000
    let (status, _) = send_json(
        &app,
        Method::PUT,
        "/api/fees/TRANSFER_INTERNAL",
        Some(&admin_token),
        Some(json!({
            "flat_fee": 10_000,
            "rate_bps": 0,
            "min_fee": 10_000,
            "max_fee": 10_000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 1) STANDARD tier: 100% fee = 10_000
    let (status, t1) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_000_000,
            "idempotency_key": "fee-std-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "t1={:?}", t1);
    assert_eq!(t1["fee"], 10_000);
    assert_eq!(t1["from_balance"], 48_990_000);

    // 2) Upgrade to GOLD -> 50% fee = 5_000
    let (status, cust_gold) = send_json(
        &app,
        Method::PATCH,
        "/api/customers/1/tier",
        Some(&admin_token),
        Some(json!({ "tier": "GOLD" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cust_gold["tier"], "GOLD");

    let (status, t2) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_000_000,
            "idempotency_key": "fee-gold-2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(t2["fee"], 5_000);
    assert_eq!(t2["from_balance"], 47_985_000);

    // 3) Upgrade to VIP -> 0% fee = 0
    let (status, _) = send_json(
        &app,
        Method::PATCH,
        "/api/customers/1/tier",
        Some(&admin_token),
        Some(json!({ "tier": "VIP" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, t3) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_000_000,
            "idempotency_key": "fee-vip-3"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(t3["fee"], 0);
    assert_eq!(t3["from_balance"], 46_985_000);

    // Verify GL 4300 collected 15_000 fee income & GL balanced
    assert_gl_balanced(&app, &admin_token).await;
    let (_, tb) = send_json(&app, Method::GET, "/api/gl/trial-balance", Some(&admin_token), None).await;
    let gl_4300 = tb["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["code"] == "4300")
        .unwrap();
    assert_eq!(gl_4300["balance"], 15_000);

    // 4) Daily limit enforcement: tighten VIP/IB daily_limit to 4_000_000
    let (_, limits) = send_json(&app, Method::GET, "/api/limits", Some(&admin_token), None).await;
    let vip_ib_id = limits
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["tier"] == "VIP" && l["channel"] == "IB")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    let (status, _) = send_json(
        &app,
        Method::PUT,
        &format!("/api/limits/{}", vip_ib_id),
        Some(&admin_token),
        Some(json!({ "per_tx_limit": 2_000_000, "daily_limit": 4_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Already debited 3_015_000 today; attempting 1_500_000 exceeds 4_000_000 daily limit
    let (status, err) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 1_500_000,
            "idempotency_key": "limit-exceed-4"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "err={:?}", err);
}

#[tokio::test]
async fn test_wave2_lockout_unlock_otp_and_change_password() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;

    // Create a staff member to test 5-strike lockout + admin unlock
    let (status, staff) = send_json(
        &app,
        Method::POST,
        "/api/admin/staff",
        Some(&admin_token),
        Some(json!({
            "username": "locktest",
            "password": "123456",
            "full_name": "Test Lock User",
            "role": "MAKER",
            "branch_id": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let uid = staff["id"].as_i64().unwrap();

    // 5 failed password attempts -> locked
    for _ in 0..5 {
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/api/auth/login",
            None,
            Some(json!({ "username": "locktest", "password": "wrong" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    // Even correct password is blocked while locked
    let (status, locked_err) = send_json(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "locktest", "password": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "locked_err={:?}", locked_err);

    // Admin unlocks user
    let (status, unlocked) = send_json(
        &app,
        Method::POST,
        &format!("/api/admin/users/{}/unlock", uid),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(unlocked["failed_login_attempts"], 0);
    assert_eq!(unlocked["locked_until"], Value::Null);

    // Now login succeeds
    let user_token = login_as(&app, "locktest").await;

    // Request & Verify OTP
    let (status, otp_req) = send_json(
        &app,
        Method::POST,
        "/api/auth/otp/request",
        Some(&user_token),
        Some(json!({ "purpose": "TRANSFER", "amount": 5_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let challenge_id = otp_req["challenge_id"].as_str().unwrap();
    let demo_otp = otp_req["demo_otp"].as_str().unwrap();

    let (status, otp_ver) = send_json(
        &app,
        Method::POST,
        "/api/auth/otp/verify",
        Some(&user_token),
        Some(json!({ "challenge_id": challenge_id, "code": demo_otp })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(otp_ver["verified"], true);

    // Change password
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/auth/change-password",
        Some(&user_token),
        Some(json!({ "old_password": "123456", "new_password": "newpass99" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Old password fails, new password succeeds
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "locktest", "password": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        Some(json!({ "username": "locktest", "password": "newpass99" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_wave3_cards_debit_credit_lock_spend_and_gl() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Issue DEBIT card & CREDIT card on account 100001 (id=1)
    let (status, debit_card) = send_json(
        &app,
        Method::POST,
        "/api/cards",
        Some(&an_token),
        Some(json!({ "account_id": 1, "card_type": "DEBIT" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "debit_card={:?}", debit_card);
    let debit_id = debit_card["id"].as_i64().unwrap();

    let (status, credit_card) = send_json(
        &app,
        Method::POST,
        "/api/cards",
        Some(&admin_token),
        Some(json!({ "account_id": 1, "card_type": "CREDIT", "credit_limit": 20_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "credit_card={:?}", credit_card);
    let credit_id = credit_card["id"].as_i64().unwrap();

    // Lock DEBIT card -> spend must fail
    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/cards/{}/status", debit_id),
        Some(&an_token),
        Some(json!({ "status": "LOCKED" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/cards/{}/spend", debit_id),
        Some(&an_token),
        Some(json!({ "amount": 500_000, "merchant": "Highlands Coffee" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Unlock DEBIT card -> spend 1_000_000 succeeds
    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/cards/{}/status", debit_id),
        Some(&an_token),
        Some(json!({ "status": "ACTIVE" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/cards/{}/spend", debit_id),
        Some(&an_token),
        Some(json!({ "amount": 1_000_000, "merchant": "WinMart" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Spend 2_500_000 on CREDIT card
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/cards/{}/spend", credit_id),
        Some(&admin_token),
        Some(json!({ "amount": 2_500_000, "merchant": "Dien May Xanh" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, cards) = send_json(&app, Method::GET, "/api/cards", Some(&admin_token), None).await;
    let updated_credit = cards.as_array().unwrap().iter().find(|c| c["id"] == credit_id).unwrap();
    assert_eq!(updated_credit["credit_used"], 2_500_000);

    let (_, txs) = send_json(
        &app,
        Method::GET,
        &format!("/api/cards/{}/transactions", credit_id),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(txs.as_array().unwrap().len(), 1);
    assert_eq!(txs[0]["merchant"], "Dien May Xanh");

    assert_gl_balanced(&app, &admin_token).await;
    let (_, tb) = send_json(&app, Method::GET, "/api/gl/trial-balance", Some(&admin_token), None).await;
    let gl_1210 = tb["accounts"].as_array().unwrap().iter().find(|a| a["code"] == "1210").unwrap();
    assert_eq!(gl_1210["balance"], 2_500_000);

    let (_, metrics) = send_json(&app, Method::GET, "/api/engine/metrics", Some(&admin_token), None).await;
    assert_eq!(metrics["ram_sqlite_consistent"], true);
}

#[tokio::test]
async fn test_wave3_overdraft_negative_balance() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let checker_token = login_as(&app, "checker").await;

    // Set overdraft_limit = 5_000_000 on account 100002 (id=2, balance=20_000_000)
    let (status, acc2) = send_json(
        &app,
        Method::PATCH,
        "/api/accounts/2/overdraft",
        Some(&checker_token),
        Some(json!({ "overdraft_limit": 5_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(acc2["overdraft_limit"], 5_000_000);

    // Transfer 23_000_000 -> balance becomes -3_000_000 (allowed because >= -5_000_000)
    let (status, trf) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&admin_token),
        Some(json!({
            "from_account_number": "100002",
            "to_account_number": "100001",
            "amount": 23_000_000,
            "idempotency_key": "od-trf-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "trf={:?}", trf);
    assert_eq!(trf["from_balance"], -3_000_000);

    // Transfer 3_000_000 more -> -6_000_000 < -5_000_000 -> rejected
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&admin_token),
        Some(json!({
            "from_account_number": "100002",
            "to_account_number": "100001",
            "amount": 3_000_000,
            "idempotency_key": "od-trf-2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    assert_gl_balanced(&app, &admin_token).await;
    let (_, metrics) = send_json(&app, Method::GET, "/api/engine/metrics", Some(&admin_token), None).await;
    assert_eq!(metrics["ram_sqlite_consistent"], true);
}

#[tokio::test]
async fn test_wave3_eod_debt_classification_provisioning_and_npl() {
    let app = setup_app().await;
    let maker_token = login_as(&app, "maker").await;
    let checker_token = login_as(&app, "checker").await;
    let admin_token = login_as(&app, "admin").await;

    // Create and disburse 10_000_000 loan
    let (status, loan) = send_json(
        &app,
        Method::POST,
        "/api/loans",
        Some(&maker_token),
        Some(json!({
            "customer_id": 1,
            "disbursement_account_id": 1,
            "principal": 10_000_000,
            "annual_rate_bps": 1200,
            "term_months": 6,
            "method": "FLAT"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let loan_id = loan["id"].as_i64().unwrap();

    let (_, req_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/loans/{}/request-disbursement", loan_id),
        Some(&maker_token),
        None,
    )
    .await;
    let apr_id = req_res["approval_id"].as_i64().unwrap();

    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/approvals/{}/approve", apr_id),
        Some(&checker_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Advance EOD +45 days (installment #1 due 2026-12-27 -> overdue 15 days -> Group 2, 5% = 500_000)
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/system/eod",
        Some(&admin_token),
        Some(json!({ "days": 45 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, loans) = send_json(&app, Method::GET, "/api/loans", Some(&admin_token), None).await;
    assert_eq!(loans[0]["debt_group"], 2);
    assert_eq!(loans[0]["overdue_days"], 15);
    assert_eq!(loans[0]["provision_amount"], 500_000);

    // Advance EOD +90 more days -> overdue 105 days -> Group 3 (NPL!), 20% = 2_000_000
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/system/eod",
        Some(&admin_token),
        Some(json!({ "days": 90 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, npl) =
        send_json(&app, Method::GET, "/api/loans/npl-summary", Some(&admin_token), None).await;
    assert_eq!(status, StatusCode::OK, "npl={:?}", npl);
    assert_eq!(npl["total_outstanding"], 10_000_000);
    assert_eq!(npl["npl_outstanding"], 10_000_000);
    assert_eq!(npl["total_provision"], 2_000_000);

    assert_gl_balanced(&app, &admin_token).await;
    let (_, tb) = send_json(&app, Method::GET, "/api/gl/trial-balance", Some(&admin_token), None).await;
    let gl_2200 = tb["accounts"].as_array().unwrap().iter().find(|a| a["code"] == "2200").unwrap();
    assert_eq!(gl_2200["balance"], 2_000_000);
}

#[tokio::test]
async fn test_wave3_bills_standing_orders_and_csv_payroll() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // 1. Bill payment 500_000 on 100001
    let (status, bill) = send_json(
        &app,
        Method::POST,
        "/api/bills/pay",
        Some(&an_token),
        Some(json!({
            "account_id": 1,
            "provider": "Điện EVN",
            "bill_code": "PE01009988",
            "amount": 500_000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bill={:?}", bill);

    let (status, bills) = send_json(&app, Method::GET, "/api/bills", Some(&an_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bills.as_array().unwrap().len(), 1);

    // 2. Standing order 1_000_000 from 100001 -> 100002 every 30 days
    let (status, sto) = send_json(
        &app,
        Method::POST,
        "/api/standing-orders",
        Some(&an_token),
        Some(json!({
            "from_account_id": 1,
            "to_account_number": "100002",
            "amount": 1_000_000,
            "frequency_days": 30,
            "description": "Tiền thuê nhà hàng tháng"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "sto={:?}", sto);
    assert_eq!(sto["next_run_date"], "2026-12-27");

    // Run EOD +30 days -> executes standing order & advances next_run_date
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/system/eod",
        Some(&admin_token),
        Some(json!({ "days": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, stos) =
        send_json(&app, Method::GET, "/api/standing-orders", Some(&an_token), None).await;
    assert_eq!(stos[0]["next_run_date"], "2027-01-26");

    // 3. Corporate CSV bulk payroll: 2 lines totaling 2_000_000 from 100001 -> 100002
    let (status, batch) = send_json(
        &app,
        Method::POST,
        "/api/corporate/payroll",
        Some(&admin_token),
        Some(json!({
            "source_account_id": 1,
            "batch_name": "Luong Thang 11",
            "csv_content": "account_number,amount,note\n100002,1500000,Luong co ban\n100002,500000,Phu cap"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "batch={:?}", batch);
    assert_eq!(batch["total_count"], 2);
    assert_eq!(batch["total_amount"], 2_000_000);

    let (_, accs) = send_json(&app, Method::GET, "/api/accounts", Some(&admin_token), None).await;
    // 100001: 50M - 500k (bill) - 1M (standing order) - 2M (payroll) = 46_500_000
    assert_eq!(accs[0]["balance"], 46_500_000);
    // 100002: 20M + 1M + 2M = 23_000_000
    assert_eq!(accs[1]["balance"], 23_000_000);

    assert_gl_balanced(&app, &admin_token).await;
    let (_, metrics) = send_json(&app, Method::GET, "/api/engine/metrics", Some(&admin_token), None).await;
    assert_eq!(metrics["ram_sqlite_consistent"], true);
}

#[tokio::test]
async fn test_wave4_aml_blacklist_and_structuring_alert() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // 1. Add account 100002 to blacklist -> transfer must return 403 Forbidden
    let (status, bl) = send_json(
        &app,
        Method::POST,
        "/api/aml/blacklist",
        Some(&admin_token),
        Some(json!({
            "entry_type": "ACCOUNT_NUMBER",
            "value": "100002",
            "reason": "Tài khoản nghi vấn rửa tiền"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let bl_id = bl["id"].as_i64().unwrap();

    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 100_000,
            "idempotency_key": "bl-block-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 2. Remove from blacklist -> transfers succeed
    let (status, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/aml/blacklist/{}", bl_id),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Deposit 10M so 100001 has 60M for 3 x 17M transfers
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/accounts/1/deposit",
        Some(&admin_token),
        Some(json!({ "amount": 10_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    for i in 1..=3 {
        let (status, _) = send_json(
            &app,
            Method::POST,
            "/api/transfers",
            Some(&an_token),
            Some(json!({
                "from_account_number": "100001",
                "to_account_number": "100002",
                "amount": 17_000_000,
                "idempotency_key": format!("structuring-{}", i)
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    // Check STRUCTURING alert raised
    let (status, alerts) = send_json(
        &app,
        Method::GET,
        "/api/aml/alerts?status=OPEN",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let arr = alerts.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["rule_code"], "STRUCTURING");
    let alert_id = arr[0]["id"].as_i64().unwrap();

    // Triage alert -> REVIEWED
    let (status, reviewed) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/aml/alerts/{}", alert_id),
        Some(&admin_token),
        Some(json!({ "status": "REVIEWED", "note": "Đã xác minh nguồn tiền hợp lệ" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reviewed["status"], "REVIEWED");
}

#[tokio::test]
async fn test_wave4_reports_balance_sheet_income_npl_and_csv() {
    let app = setup_app().await;
    let admin_token = login_as(&app, "admin").await;
    let an_token = login_as(&app, "an.nguyen").await;

    // Run EOD +10 days to generate savings interest expense (GL 5000)
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/system/eod",
        Some(&admin_token),
        Some(json!({ "days": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, bs) = send_json(
        &app,
        Method::GET,
        "/api/reports/balance-sheet",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bs={:?}", bs);
    assert_eq!(bs["is_balanced"], true);
    assert_eq!(bs["total_assets"], bs["total_liabilities_and_equity"]);

    let (status, is) = send_json(
        &app,
        Method::GET,
        "/api/reports/income-statement",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let net = is["total_income"].as_i64().unwrap() - is["total_expense"].as_i64().unwrap();
    assert_eq!(is["net_profit"], net);

    let (status, npl) =
        send_json(&app, Method::GET, "/api/reports/npl", Some(&admin_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(npl["groups"].as_array().unwrap().len(), 5);

    // Export CSV statement as customer
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/accounts/1/entries.csv")
        .header("Authorization", format!("Bearer {}", an_token))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("text/csv; charset=utf-8")
    );
    let body_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let csv_text = String::from_utf8(body_bytes.to_vec()).unwrap();
    assert!(csv_text.starts_with('\u{FEFF}'));
    assert!(csv_text.contains("ID,Thời gian,Chiều,Số tiền (VND),Bằng chữ,Số dư sau GD,Nội dung"));
    assert!(csv_text.contains("50000000"));
}

#[tokio::test]
async fn test_wave4_notifications_persisted_and_mark_read() {
    let app = setup_app().await;
    let an_token = login_as(&app, "an.nguyen").await;
    let binh_token = login_as(&app, "binh.tran").await;

    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/transfers",
        Some(&an_token),
        Some(json!({
            "from_account_number": "100001",
            "to_account_number": "100002",
            "amount": 250_000,
            "idempotency_key": "notif-trf-1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Both sender and receiver receive notifications
    let (status, an_notifs) =
        send_json(&app, Method::GET, "/api/notifications", Some(&an_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(an_notifs["unread_count"], 1);
    let nid = an_notifs["notifications"][0]["id"].as_i64().unwrap();

    let (status, binh_notifs) =
        send_json(&app, Method::GET, "/api/notifications", Some(&binh_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(binh_notifs["unread_count"], 1);

    // Mark single notification read
    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/notifications/{}/read", nid),
        Some(&an_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, an_after) =
        send_json(&app, Method::GET, "/api/notifications", Some(&an_token), None).await;
    assert_eq!(an_after["unread_count"], 0);

    // Mark all read for binh
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/notifications/read-all",
        Some(&binh_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, binh_after) =
        send_json(&app, Method::GET, "/api/notifications", Some(&binh_token), None).await;
    assert_eq!(binh_after["unread_count"], 0);
}
