use axum::{Json, extract::State};

use crate::{
    auth::{AuthUser, require_any_permission, require_permission},
    db::AppState,
    error::AppResult,
    models::{EngineBenchmarkRequest, EngineBenchmarkResponse, EngineMetricsResponse},
};

/// GET /api/engine/metrics
pub async fn metrics(
    State(state): State<AppState>,
    user: AuthUser,
) -> AppResult<Json<EngineMetricsResponse>> {
    require_any_permission(&user, &["engine.read", "dashboard.read", "engine.benchmark"])?;
    let res = state.engine.metrics(&state.pool).await?;
    Ok(Json(res))
}

/// POST /api/engine/benchmark
pub async fn benchmark(
    State(state): State<AppState>,
    user: AuthUser,
    body: Option<Json<EngineBenchmarkRequest>>,
) -> AppResult<Json<EngineBenchmarkResponse>> {
    require_permission(&user, "engine.benchmark")?;
    let tx_count = body.and_then(|Json(b)| b.tx_count).unwrap_or(1_000_000);
    let engine = state.engine.clone();
    // Chạy trên blocking pool để không chiếm dụng Tokio async worker trong lúc stress test
    let res = tokio::task::spawn_blocking(move || engine.run_benchmark(tx_count))
        .await
        .map_err(|e| crate::error::AppError::Internal(format!("Benchmark task panic: {}", e)))?;
    Ok(Json(res))
}
