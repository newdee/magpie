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
mod tray;

pub(crate) use settings::*;
pub(crate) use stars::*;
pub(crate) use local::*;
pub(crate) use preview::*;
pub(crate) use hotkeys::*;
pub(crate) use recall::*;
pub(crate) use workspaces::*;
pub(crate) use apps::*;
pub(crate) use actions::*;
pub(crate) use indexing::*;
pub(crate) use mcp_host::*;
pub(crate) use clipboard::*;
pub(crate) use web::*;
pub(crate) use models::*;
pub(crate) use tray::*;
