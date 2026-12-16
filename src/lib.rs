//! Chess Position Analyzer — a desktop study board powered by Stockfish.
//!
//! The crate is split into small, testable pieces:
//!
//! * [`position`] / [`fen`] / [`pgn`] — chess rules, FEN parsing, PGN and SAN
//! * [`score`] / [`uci`] — engine score formatting and UCI message parsing
//! * [`engine`] / [`graph`] — background UCI engine process and batch
//!   evaluation of a whole game
//! * [`discovery`] — finding installed engines
//! * [`bootstrap`] — automatic, checksum-verified Stockfish installation
//! * [`config`] — persistent user settings
//! * [`icon`] — embedded application icon
//! * [`app`] — the egui desktop interface

pub mod app;
pub mod bootstrap;
pub mod config;
pub mod discovery;
pub mod engine;
pub mod fen;
pub mod graph;
pub mod icon;
pub mod pgn;
pub mod position;
pub mod score;
pub mod uci;

/// Application name shown in window titles and messages.
pub const APP_NAME: &str = "Chess Position Analyzer";

/// Application version (from `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
