use chrono::Utc;
use sqlx::{SqliteConnection, SqlitePool};

use crate::{
    error::{AppError, AppResult},
    models::{
        GlJournalRow, GlJournalView, GlLineView, TrialBalanceAccount, TrialBalanceResponse,
        TrialBalanceRow,
    },
};

/// Ghi bút toán sổ cái kép (Double-Entry) trong cùng một SQL transaction.
/// Kiểm tra bất biến kế toán: Tổng Nợ (SUM debit) PHẢI bằng Tổng Có (SUM credit).
pub async fn post_journal(
    conn: &mut SqliteConnection,
    reference: &str,
    description: &str,
    business_date: &str,
    lines: &[(&str, i64, i64)],
) -> AppResult<i64> {
    let total_debit: i64 = lines.iter().map(|(_, d, _)| *d).sum();
    let total_credit: i64 = lines.iter().map(|(_, _, c)| *c).sum();

    if total_debit <= 0 || total_debit != total_credit {
        return Err(AppError::Internal(format!(
            "Bút toán GL mất cân đối: DR={} != CR={}",
            total_debit, total_credit
        )));
    }

    let created_at = Utc::now().to_rfc3339();
    let journal_id: i64 = sqlx::query_scalar(
        "INSERT INTO gl_journals (reference, description, business_date, created_at) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind(reference)
    .bind(description)
    .bind(business_date)
    .bind(&created_at)
    .fetch_one(&mut *conn)
    .await?;

    for &(gl_code, debit, credit) in lines {
        if debit == 0 && credit == 0 {
            continue;
        }
        sqlx::query(
            "INSERT INTO gl_lines (journal_id, gl_code, debit, credit) VALUES (?, ?, ?, ?)",
        )
        .bind(journal_id)
        .bind(gl_code)
        .bind(debit)
        .bind(credit)
        .execute(&mut *conn)
        .await?;
    }

    Ok(journal_id)
}

/// Lấy Bảng cân đối thử (Trial Balance) để xác minh Tổng Nợ == Tổng Có.
pub async fn get_trial_balance(pool: &SqlitePool) -> AppResult<TrialBalanceResponse> {
    let rows: Vec<TrialBalanceRow> = sqlx::query_as(
        r#"
        SELECT
            ga.code,
            ga.name,
            ga.account_type,
            COALESCE(SUM(gl.debit), 0) AS total_debit,
            COALESCE(SUM(gl.credit), 0) AS total_credit
        FROM gl_accounts ga
        LEFT JOIN gl_lines gl ON gl.gl_code = ga.code
        GROUP BY ga.code, ga.name, ga.account_type
        ORDER BY ga.code ASC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut grand_total_debit: i64 = 0;
    let mut grand_total_credit: i64 = 0;

    let accounts = rows
        .into_iter()
        .map(|r| {
            grand_total_debit += r.total_debit;
            grand_total_credit += r.total_credit;
            // Tài sản & Chi phí tăng bên Nợ; Nguồn vốn, Vốn CSH & Doanh thu tăng bên Có.
            let balance = match r.account_type.as_str() {
                "ASSET" | "EXPENSE" => r.total_debit - r.total_credit,
                _ => r.total_credit - r.total_debit,
            };
            TrialBalanceAccount {
                code: r.code,
                name: r.name,
                account_type: r.account_type,
                total_debit: r.total_debit,
                total_credit: r.total_credit,
                balance,
            }
        })
        .collect();

    Ok(TrialBalanceResponse {
        accounts,
        grand_total_debit,
        grand_total_credit,
        is_balanced: grand_total_debit == grand_total_credit,
    })
}

/// Lấy nhật ký các bút toán sổ cái (kèm chi tiết từng dòng Nợ/Có).
pub async fn get_journals(pool: &SqlitePool) -> AppResult<Vec<GlJournalView>> {
    let journals: Vec<GlJournalRow> = sqlx::query_as(
        "SELECT id, reference, description, business_date, created_at FROM gl_journals ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await?;

    let mut result = Vec::with_capacity(journals.len());
    for j in journals {
        let lines: Vec<GlLineView> = sqlx::query_as(
            r#"
            SELECT gl.gl_code, ga.name AS gl_name, gl.debit, gl.credit
            FROM gl_lines gl
            JOIN gl_accounts ga ON ga.code = gl.gl_code
            WHERE gl.journal_id = ?
            ORDER BY gl.id ASC
            "#,
        )
        .bind(j.id)
        .fetch_all(pool)
        .await?;

        result.push(GlJournalView {
            id: j.id,
            reference: j.reference,
            description: j.description,
            business_date: j.business_date,
            created_at: j.created_at,
            lines,
        });
    }

    Ok(result)
}
