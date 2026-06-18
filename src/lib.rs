//! wylde-images — standalone image service (ComfyUI proxy + gallery library).
//!
//! Two surfaces over one set of logic (`comfy` + `library`):
//!   * an **action-verb pipe** (`service`) on `\\.\pipe\wylde-images` for
//!     Core / other consumers;
//!   * a **loopback gallery UI** (`http`) on `127.0.0.1:<ui_port>`,
//!     surfaced in the GUI as an iframe.
//!
//! Removable sibling Service — Core works with or without it. See README.

pub mod comfy;
pub mod config;
pub mod http;
pub mod library;
pub mod service;

pub use service::{install, reset_for_tests, stop};
