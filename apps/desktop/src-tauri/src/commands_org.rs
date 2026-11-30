//! Faz 4 IPC: Düzenle (kümeleme önerileri, plan, uygula), Yinelenenler, Geri al. Sözleşme: `ipc-contract.ts`.
//! Uzun işler ayrı bağlantı + `spawn_blocking` ile (okuyucu kilidi await üzerinden tutulmaz).

use crate::state::AppState;
use dizin_actions::{ActionKind, ApplyReport, Batch, Plan};
use dizin_index::{ClusterRow, FileRow, Index};
use dizin_pipeline::{DupGroup, OrganizeParams, Proposal};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    format!("{e}")
}

#[derive(Serialize, Clone)]
pub struct OrganizeProgress {
    pub phase: String, // cluster | name | done
    pub done: usize,
    pub total: usize,
}

#[derive(Serialize)]
pub struct PlanAction {
    pub kind: String,
    pub src: String,
    pub dst: Option<String>,
}

#[derive(Serialize)]
pub struct PlanSummary {
    pub batch_id: String,
    pub root: String,
    pub moves: usize,
    pub mkdirs: usize,
    pub actions: Vec<PlanAction>,
    pub skipped: Vec<(String, String)>,
}

#[derive(Serialize)]
pub struct ApplyOut {
    pub batch_id: String,
    pub applied: usize,
    /// Yalnızca taşıma/yeniden adlandırma/çöp (mkdir hariç)
    pub moved: usize,
    pub skipped: Vec<(String, String)>,
}

#[derive(Deserialize)]
pub struct Selection {
    pub cluster_id: i64,
    pub target_folder: Option<String>,
}

#[derive(Serialize)]
pub struct ClusterDto {
    #[serde(flatten)]
    pub row: ClusterRow,
    pub sample: Vec<FileRow>,
}

fn plan_summary(p: &Plan) -> PlanSummary {
    PlanSummary {
        batch_id: p.batch_id.clone(),
        root: p.root.display().to_string(),
        moves: p.moves(),
        mkdirs: p.actions.iter().filter(|a| a.kind == ActionKind::Mkdir).count(),
        actions: p.actions.iter().map(|a| PlanAction { kind: a.kind.as_str().into(), src: a.src.display().to_string(), dst: a.dst.as_ref().map(|d| d.display().to_string()) }).collect(),
        skipped: p.skipped.iter().map(|(p, r)| (p.display().to_string(), r.clone())).collect(),
    }
}

fn apply_out(r: ApplyReport) -> ApplyOut {
    ApplyOut { batch_id: r.batch_id, applied: r.applied, moved: r.moved, skipped: r.skipped.into_iter().map(|(p, r)| (p.display().to_string(), r)).collect() }
}

#[tauri::command(rename_all = "snake_case")]
pub fn cluster_members(state: State<'_, AppState>, cluster_id: i64) -> CmdResult<Vec<FileRow>> {
    let idx = state.reader.lock().map_err(err)?;
    Ok(idx.cluster_members(cluster_id).map_err(err)?.into_iter().map(|(f, _)| f).collect())
}

/// Ayrı bağlantıyla bloklayan iş (hash, kümeleme). Sonuç Tauri runtime'ına döner.
async fn with_own_index<T: Send + 'static>(db: PathBuf, f: impl FnOnce(&Index) -> anyhow::Result<T> + Send + 'static) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<T> {
        let idx = Index::open(&db)?;
        f(&idx)
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))
}

// ---------- Düzenle ----------

#[tauri::command(rename_all = "snake_case")]
pub async fn organize_propose(app: AppHandle, state: State<'_, AppState>, root_id: i64, prefix: String, min_cluster_size: Option<usize>) -> CmdResult<Vec<Proposal>> {
    // LLM istemcisi (varsa); Ultralite/Klasik → şablon adlar
    let client = if state.ai.available() && state.ai.profile() != dizin_core::Profile::Ultralite { state.ai.client().await.ok() } else { None };
    let db = state.db_path.clone();
    let app2 = app.clone();
    let props = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Vec<Proposal>> {
        let idx = Index::open(&db)?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let params = OrganizeParams { min_cluster_size, ..Default::default() };
        rt.block_on(dizin_pipeline::organize::propose(&idx, client.as_ref(), root_id, &prefix, &params, |phase, done, total| {
            let _ = app2.emit("organize-progress", OrganizeProgress { phase: phase.into(), done, total });
        }))
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("organize-progress", OrganizeProgress { phase: "done".into(), done: props.len(), total: props.len() });
    Ok(props)
}

#[tauri::command(rename_all = "snake_case")]
pub fn organize_plan(state: State<'_, AppState>, selections: Vec<Selection>) -> CmdResult<PlanSummary> {
    let idx = state.reader.lock().map_err(err)?;
    let sel: Vec<(i64, Option<String>)> = selections.into_iter().map(|s| (s.cluster_id, s.target_folder.filter(|t| !t.trim().is_empty()))).collect();
    let plan = dizin_pipeline::organize::plan(&idx, &sel).map_err(|e| format!("{e:#}"))?;
    Ok(plan_summary(&plan))
}

#[tauri::command(rename_all = "snake_case")]
pub fn organize_apply(app: AppHandle, state: State<'_, AppState>, selections: Vec<Selection>) -> CmdResult<ApplyOut> {
    let idx = state.reader.lock().map_err(err)?;
    let ids: Vec<i64> = selections.iter().map(|s| s.cluster_id).collect();
    let sel: Vec<(i64, Option<String>)> = selections.into_iter().map(|s| (s.cluster_id, s.target_folder.filter(|t| !t.trim().is_empty()))).collect();
    let plan = dizin_pipeline::organize::plan(&idx, &sel).map_err(|e| format!("{e:#}"))?;
    let rep = dizin_pipeline::organize::apply(&idx, &plan, &ids).map_err(|e| format!("{e:#}"))?;
    if let Ok(s) = idx.stats() {
        let _ = app.emit("stats-changed", &s);
    }
    Ok(apply_out(rep))
}

#[tauri::command(rename_all = "snake_case")]
pub fn clusters_list(state: State<'_, AppState>, root_id: Option<i64>, cluster_state: Option<String>) -> CmdResult<Vec<ClusterDto>> {
    let idx = state.reader.lock().map_err(err)?;
    let rows = idx.clusters(root_id, cluster_state.as_deref()).map_err(err)?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let sample = idx.cluster_members(row.id).map_err(err)?.into_iter().take(6).map(|(f, _)| f).collect();
        out.push(ClusterDto { row, sample });
    }
    Ok(out)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cluster_update(state: State<'_, AppState>, cluster_id: i64, name: Option<String>, suggested_folder: Option<String>) -> CmdResult<()> {
    let idx = state.reader.lock().map_err(err)?;
    let folder = suggested_folder.map(|f| f.split(['/', '\\']).map(|s| dizin_core::text::sanitize_label(s, 60)).filter(|s| !s.is_empty() && s != "." && s != "..").collect::<Vec<_>>().join("/"));
    idx.update_cluster(cluster_id, name.as_deref().map(|n| n.trim()).filter(|n| !n.is_empty()), folder.as_deref()).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cluster_set_state(state: State<'_, AppState>, cluster_id: i64, cluster_state: String) -> CmdResult<()> {
    if !matches!(cluster_state.as_str(), "proposed" | "accepted" | "dismissed") {
        return Err("geçersiz durum".into());
    }
    state.reader.lock().map_err(err)?.set_cluster_state(cluster_id, &cluster_state).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cluster_remove_member(state: State<'_, AppState>, cluster_id: i64, file_id: i64) -> CmdResult<()> {
    state.reader.lock().map_err(err)?.remove_cluster_member(cluster_id, file_id).map_err(err)
}

// ---------- Yinelenenler ----------

#[tauri::command(rename_all = "snake_case")]
pub async fn dupes_find(app: AppHandle, state: State<'_, AppState>, root_id: Option<i64>, near: bool) -> CmdResult<Vec<DupGroup>> {
    let db = state.db_path.clone();
    let app2 = app.clone();
    with_own_index(db, move |idx| {
        let mut groups = dizin_pipeline::find_exact(idx, root_id, |d, t| {
            let _ = app2.emit("organize-progress", OrganizeProgress { phase: "hash".into(), done: d, total: t });
        })?;
        if near {
            groups.extend(dizin_pipeline::find_near_docs(idx, root_id, 0.96, 0.8, |d, t| {
                let _ = app2.emit("organize-progress", OrganizeProgress { phase: "similar".into(), done: d, total: t });
            })?);
        }
        let _ = app2.emit("organize-progress", OrganizeProgress { phase: "done".into(), done: groups.len(), total: groups.len() });
        Ok(groups)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub fn dupes_trash(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<ApplyOut> {
    let idx = state.reader.lock().map_err(err)?;
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let Some(first) = files.first() else { return Err("dosya seçilmedi".into()) };
    let root = idx.find_by_abs_path(first).map_err(err)?.map(|f| PathBuf::from(f.root_path)).ok_or("dosya indekste yok")?;
    let plan = dizin_actions::plan_trash(&root, &files);
    let rep = dizin_actions::apply(&idx, &plan).map_err(|e| format!("{e:#}"))?;
    if let Ok(s) = idx.stats() {
        let _ = app.emit("stats-changed", &s);
    }
    Ok(apply_out(rep))
}

// ---------- Geri al ----------

#[tauri::command(rename_all = "snake_case")]
pub fn undo_list(state: State<'_, AppState>, limit: Option<usize>) -> CmdResult<Vec<Batch>> {
    let idx = state.reader.lock().map_err(err)?;
    dizin_actions::list_batches(&idx, limit.unwrap_or(50)).map_err(err)
}

#[tauri::command(rename_all = "snake_case")]
pub fn undo_apply(app: AppHandle, state: State<'_, AppState>, batch_id: String) -> CmdResult<ApplyOut> {
    let idx = state.reader.lock().map_err(err)?;
    let rep = dizin_actions::undo(&idx, &batch_id).map_err(|e| format!("{e:#}"))?;
    if let Ok(s) = idx.stats() {
        let _ = app.emit("stats-changed", &s);
    }
    Ok(apply_out(rep))
}
