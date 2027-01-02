//! Platform-independent application policies. No GPUI or Win32 types cross this boundary.
pub mod capture;
pub mod capture_service;
pub mod config;
#[cfg(windows)]
pub mod credentials;
#[path = "editor_scene.rs"]
pub mod editor;
pub mod feedback;
pub mod hotkeys;
pub mod i18n;
pub mod imaging;
pub mod llm;
pub mod ports;
pub mod recognition;
pub mod runtime;
pub mod settings;
pub mod theme;
pub mod translation;
