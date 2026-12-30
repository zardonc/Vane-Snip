//! Platform-independent application policies. No GPUI or Win32 types cross this boundary.
pub mod capture;
pub mod config;
#[path = "editor_scene.rs"]
pub mod editor;
pub mod i18n;
pub mod imaging;
pub mod ports;
pub mod recognition;
pub mod runtime;
pub mod theme;
