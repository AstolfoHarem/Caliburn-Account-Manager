//! The whole interface, drawn by this program itself.
pub mod accounts;
pub mod addons;
pub mod app;
pub mod clips;
pub mod closed;
pub mod control;
#[cfg(any(debug_assertions, feature = "checks"))]
pub mod demo;
pub mod dialogs;
pub mod drop;
mod editor;
pub mod find;
pub mod friends;
pub mod gallery;
pub mod inspector;
pub mod items;
pub mod kit;
pub mod lang;
pub mod layers;
pub mod loading;
pub mod menu;
pub mod motion;
pub mod notice;
pub mod paint;
pub mod player;
pub mod proxies;
pub mod raster;
pub mod run;
pub mod screen;
pub mod servers;
pub mod settings;
pub mod setup;
pub mod sound;
pub mod storage;
pub mod tags;
pub mod themes;
pub mod timer;
pub mod tones;
pub mod window;

/// Where the open account, closed groups and chosen games are kept. Not set in demos.
pub static MEMORY: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
/// Loads the bytes of a picture by its address. Not set in demos.
pub static PICTURES: std::sync::OnceLock<fn(&str) -> Option<Vec<u8>>> = std::sync::OnceLock::new();
