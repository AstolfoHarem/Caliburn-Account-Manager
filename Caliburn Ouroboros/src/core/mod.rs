//! Everything below the window: accounts, files, Roblox calls, launching.
//! The interface uses `call`, `connect`, `begin` and `finish`. Cookies and passwords never leave this module.

/// A pattern that is read once.
macro_rules! regex {
    ($pattern:expr) => {{
        static READ: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new($pattern).expect("a fixed pattern"));
        &*READ
    }};
}

pub mod account;
pub mod account_control;
pub mod accounts;
pub mod addons;
pub mod afk;
pub mod avatars;
pub mod backup;
mod bridge;
pub mod cleanup;
pub mod client_settings;
pub mod clipping;
pub mod clips;
pub mod closing;
pub mod cryptography;
pub mod destination;
pub mod discord;
pub mod editor;
pub mod engine;
pub mod friends;
pub mod game_store;
pub mod history;
pub mod http;
pub mod in_use;
pub mod ini;
pub mod inventory;
pub mod launcher;
pub mod live;
pub mod local;
pub mod log;
pub mod multi_roblox;
pub mod outside;
pub mod packs;
pub mod paths;
pub mod pictures;
pub mod places;
pub mod playtime;
pub mod players;
pub mod power;
pub mod presence;
#[cfg(any(test, debug_assertions, feature = "checks"))]
pub mod pretend;
pub mod private_servers;
pub mod program;
pub mod programs;
pub mod secrets;
pub mod servers;
pub mod settings;
pub mod setup;
pub mod shell;
pub mod signature;
pub mod stage;
#[cfg(test)]
mod tests;
pub mod theme;
pub mod tools;
pub mod ui;
pub mod updater;
pub mod watcher;

pub use bridge::call;
#[cfg(test)]
pub use program::{begin, finish};
pub use ui::connect;

/// Why something did not work.
#[derive(Debug, Clone)]
pub enum Fail {
    /// A message the user should read.
    Problem(String),
    /// The user stopped it. Shows nothing.
    Cancelled,
    /// A bug or a broken system. Goes to the log, the user sees a general message.
    Error(String),
}
pub type Out<T = ()> = Result<T, Fail>;

pub fn problem<T>(text: impl Into<String>) -> Out<T> { Err(Fail::Problem(text.into())) }

impl std::fmt::Display for Fail {
    fn fmt(&self, to: &mut std::fmt::Formatter) -> std::fmt::Result {
        to.write_str(match self { Fail::Problem(text) | Fail::Error(text) => text, Fail::Cancelled => "Stopped" })
    }
}

impl std::error::Error for Fail {}
impl From<std::io::Error> for Fail { fn from(error: std::io::Error) -> Self { Fail::Error(error.to_string()) } }
impl From<windows::core::Error> for Fail { fn from(error: windows::core::Error) -> Self { Fail::Error(error.to_string()) } }
impl From<serde_json::Error> for Fail { fn from(error: serde_json::Error) -> Self { Fail::Error(error.to_string()) } }
