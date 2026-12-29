// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
#[cfg(feature = "activity")]
pub mod activity;
pub mod agents;
pub mod apps;
pub mod audio;
pub mod clipboard;
pub mod desktop;
pub mod files;
pub mod image;
pub mod keys;
pub mod media;
pub mod net;
pub mod notify;
pub mod power;
pub mod privacy;
#[cfg(feature = "activity")]
pub mod rtop;
pub mod scan;
pub mod sqlite;
pub mod stats;
pub mod temperature;
#[cfg(feature = "activity")]
pub mod steam_activity;
pub mod taskbar;
pub mod tray;
pub mod util;
pub mod wallpaper;
pub mod web;
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
