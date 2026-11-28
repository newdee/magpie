//! Workspaces: saved sets of files, folders and links opened together.

use crate::*;

/// A workspace as a result row: its name, what is in it, the match score.
#[derive(serde::Serialize)]
pub(crate) struct WorkspaceHit {
    #[serde(flatten)]
    pub(crate) ws: magpie_core::workspace::Workspace,
    pub(crate) score: f32,
}

#[tauri::command]
pub(crate) async fn search_workspaces(state: State<'_, AppState>, query: String) -> Result<Vec<WorkspaceHit>, String> {
    let conn = state.db.lock().await;
    Ok(magpie_core::workspace::search(&conn, &query)
        .map_err(err_str)?
        .into_iter()
        .map(|(ws, score)| WorkspaceHit { ws, score })
        .collect())
}

#[tauri::command]
pub(crate) async fn list_workspaces(state: State<'_, AppState>) -> Result<Vec<magpie_core::workspace::Workspace>, String> {
    let conn = state.db.lock().await;
    magpie_core::workspace::list(&conn).map_err(err_str)
}

#[tauri::command]
pub(crate) async fn workspace_add(
    state: State<'_, AppState>,
    name: String,
    item: magpie_core::workspace::Item,
) -> Result<magpie_core::workspace::Workspace, String> {
    let conn = state.db.lock().await;
    magpie_core::workspace::add(&conn, &name, item, unix_now()).map_err(err_str)
}

#[tauri::command]
pub(crate) async fn workspace_remove_item(state: State<'_, AppState>, name: String, kind: String, target: String) -> Result<(), String> {
    let conn = state.db.lock().await;
    magpie_core::workspace::remove_item(&conn, &name, &kind, &target, unix_now()).map_err(err_str)
}

#[tauri::command]
pub(crate) async fn workspace_delete(state: State<'_, AppState>, name: String) -> Result<(), String> {
    let conn = state.db.lock().await;
    magpie_core::workspace::delete(&conn, &name).map_err(err_str)
}

/// Open everything in a workspace, in its order, by the same rules as
/// opening each one alone: files only inside indexed folders and never a
/// program, apps only while installed, pages only over http(s). One that
/// cannot open does not stop the rest; the answer lists those (and, under
/// `MAGPIE_OPEN_DRYRUN`, what would have opened). The palette goes away
/// once everything opened.
#[tauri::command]
pub(crate) async fn open_workspace(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<Vec<String>, String> {
    let ws = {
        let conn = state.db.lock().await;
        magpie_core::workspace::list(&conn)
            .map_err(err_str)?
            .into_iter()
            .find(|w| w.name.to_lowercase() == name.to_lowercase())
            .ok_or("no such workspace")?
    };
    let dry = open_dry_run();
    let mut report = Vec::new();
    for item in &ws.items {
        let t = item.target.as_str();
        let outcome: Result<(), String> = match item.kind.as_str() {
            "file" => {
                let allowed = {
                    let conn = state.db.lock().await;
                    files::path_is_allowed(&conn, t).map_err(err_str)?
                };
                let ext = Path::new(t).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if !allowed {
                    Err("outside indexed folders".into())
                } else if RUNNABLE_EXTS.contains(&ext.as_str()) {
                    Err("a program, not opened from here".into())
                } else if !Path::new(t).exists() {
                    Err("no longer there".into())
                } else if dry {
                    Ok(())
                } else {
                    open_default(Path::new(t), "a workspace")
                }
            }
            "app" => {
                let installed = state.apps.lock().unwrap().iter().any(|a| a.target == t);
                if !installed || !magpie_core::apps::target_exists(t) {
                    Err("not installed".into())
                } else if dry {
                    Ok(())
                } else {
                    start_app(t, "a workspace")
                }
            }
            "url" if t.starts_with("https://") || t.starts_with("http://") => {
                if dry {
                    Ok(())
                } else {
                    open_web(&app, t, "a workspace")
                }
            }
            _ => Err("cannot be opened".into()),
        };
        match outcome {
            Ok(()) if dry => report.push(format!("dry run: open {} {t}", item.kind)),
            Ok(()) => {}
            Err(e) => report.push(format!("{}: {e}", item.title)),
        }
    }
    if report.is_empty() {
        hide_palette(&app);
    }
    Ok(report)
}

// ---------- pinned folders (pins.rs) ----------

