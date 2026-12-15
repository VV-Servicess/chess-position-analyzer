//! Chess Position Analyzer — a desktop study board powered by Stockfish.
//!
//! The crate is split into small, testable pieces:
//!
//! * [`position`] / [`fen`] — chess rules, FEN parsing and SAN variations
//! * [`score`] / [`uci`] — engine score formatting and UCI message parsing
//! * [`engine`] — background UCI engine process
//! * [`discovery`] — finding installed engines
//! * [`bootstrap`] — automatic Stockfish download and installation
//! * [`config`] — persistent user settings
//! * [`app`] — the egui desktop interface

pub mod app;
pub mod bootstrap;
pub mod config;
pub mod discovery;
pub mod engine;
pub mod fen;
pub mod position;
pub mod score;
pub mod uci;

/// Application name shown in window titles and messages.
pub const APP_NAME: &str = "Chess Position Analyzer";

/// Application version (from `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
