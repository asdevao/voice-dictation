use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::types::{GetUsageHeatmapReq, GetUsageOverviewReq, HeatmapDay, UsageOverview};

#[tauri::command]
pub async fn get_usage_overview(
    state: State<'_, AppState>,
    req: GetUsageOverviewReq,
) -> AppResult<UsageOverview> {
    let db = state.db.clone();
    let baseline_cpm = state.settings_snapshot().typing_baseline_cpm;
    tokio::task::spawn_blocking(move || db.get_usage_overview(req.mode, baseline_cpm))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn get_usage_heatmap(
    state: State<'_, AppState>,
    req: GetUsageHeatmapReq,
) -> AppResult<Vec<HeatmapDay>> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.get_usage_heatmap(&req.month))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}
