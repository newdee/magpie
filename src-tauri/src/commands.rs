//! Tauri commands and the background work behind them, one module per feature.

mod settings;
mod stars;
mod local;
mod preview;
mod hotkeys;
mod recall;
mod workspaces;
mod apps;
mod actions;
mod indexing;
mod mcp_host;
mod clipboard;
mod web;
mod models;
mod notices;
mod bin;

pub(crate) use stars::*;
pub(crate) use local::*;
pub(crate) use hotkeys::*;
pub(crate) use recall::*;
pub(crate) use apps::*;
pub(crate) use actions::*;
pub(crate) use indexing::*;
pub(crate) use mcp_host::*;
pub(crate) use clipboard::*;
pub(crate) use web::*;
pub(crate) use models::*;
pub(crate) use notices::*;

/// Every command the frontend can invoke, for `Builder::invoke_handler`.
pub(crate) fn invoke_handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        stars::search_stars,
        settings::get_status,
        stars::set_token,
        stars::start_sync,
        stars::open_repo,
        local::search_local,
        bin::search_bin,
        bin::bin_count,
        bin::restore_bin,
        bin::purge_bin,
        bin::preview_bin,
        bin::open_bin,
        bin::open_full_disk_access_settings,
        local::search_by_image,
        preview::preview_thumb,
        settings::set_max_file_mb,
        hotkeys::set_hotkey,
        models::set_hf_endpoint,
        local::list_folders,
        local::add_folder,
        local::add_folders,
        local::common_places,
        actions::file_origin,
        actions::web_details,
        recall::recall_today,
        recall::recall_skip,
        recall::today_line,
        local::get_pinned_folders,
        local::set_pinned_folders,
        local::pinned_rows,
        local::open_folder,
        local::folder_files,
        apps::search_scripts,
        apps::run_script,
        apps::scripts_folder,
        apps::open_scripts_folder,
        apps::set_scripts_folder,
        workspaces::search_workspaces,
        workspaces::list_workspaces,
        workspaces::workspace_add,
        workspaces::workspace_remove_item,
        workspaces::workspace_delete,
        workspaces::open_workspace,
        actions::app_choices,
        actions::get_edit_rules,
        actions::set_edit_rules,
        actions::edit_file,
        local::remove_folder,
        local::index_local,
        local::rebuild_folder,
        stars::rebuild_stars,
        stars::disconnect_github,
        apps::set_app_folder,
        models::set_semantic,
        models::pause_semantic,
        models::pause_image_semantic,
        models::set_image_semantic,
        models::set_text_model,
        models::set_image_model,
        actions::run_action,
        apps::top_processes,
        web::search_web,
        apps::search_apps,
        apps::launch_app,
        web::sync_bookmarks_now,
        clipboard::search_clips,
        clipboard::copy_image_clip,
        clipboard::set_clipboard_enabled,
        clipboard::set_clip_retention,
        clipboard::set_clip_max_entries,
        clipboard::delete_clip,
        clipboard::clear_clips_now,
        clipboard::copy_clip,
        settings::set_ui_lang,
        apps::set_app_aliases,
        indexing::set_video_indexing,
        indexing::set_video_decode,
        preview::get_preview,
        settings::record_hit_use,
        clipboard::paste_clip,
        preview::play_video,
        settings::export_settings,
        settings::import_settings,
        settings::set_update_badge,
        models::set_ocr,
        models::set_tesseract_path,
        models::set_ocr_pdf,
        notices::set_term_notify,
        actions::calc_query,
        clipboard::toggle_pin_clip,
        clipboard::copy_file_clip,
        settings::open_log_dir,
        settings::open_accessibility_settings,
        crate::take_launch_request,
        local::open_file,
        crate::restart_for_update,
        crate::resize_palette,
        crate::note_palette_misfit,
        crate::dismiss,
        crate::hide_palette_window,
        crate::palette_painted,
        crate::preview_window::show_preview,
        crate::preview_window::hide_preview,
        recall::recent_hits,
        recall::append_note,
        recall::search_notes,
        recall::set_note_path,
        recall::open_note_file,
        hotkeys::set_selection_hotkey,
        indexing::set_skip_worktrees,
        indexing::set_index_threads,
        mcp_host::set_mcp,
        mcp_host::rotate_mcp_token,
        local::set_watch,
        local::set_rescan_minutes,
        settings::get_autostart,
        settings::set_autostart,
        apps::app_icon,
        apps::search_commands,
        apps::run_system_command,
        apps::list_processes,
        apps::end_process,
        actions::open_path_default,
        apps::reveal_app,
        apps::run_app_as_admin,
        preview::pdf_markdown,
        preview::save_pdf_markdown,
        clipboard::copy_png,
        apps::refresh_app_icons,
        apps::browser_icon,
        web::web_sources,
        clipboard::ocr_clipboard,
        apps::list_port_processes,
        actions::installed_editors,
        actions::open_in_terminal,
        actions::open_in_editor,
        actions::trash_path,
        apps::cached_app_icons,
        clipboard::clip_diff,
        recall::recent_downloads,
        clipboard::save_clip_image,
        actions::start_timer,
        actions::list_timers,
        actions::cancel_timer,
    ]
}
