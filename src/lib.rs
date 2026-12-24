//! Shared Notification Lab model, persistence, diagnostics, and CLI protocol.
//! The GPUI workbench and the `notiflab` client both use this crate.

pub mod cli;
pub mod diagnostics;
pub mod model;
pub mod paths;
pub mod service;

pub const APP_NAME: &str = "Notification Lab";
pub const APP_ID: &str = "com.notificationlab.app";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
