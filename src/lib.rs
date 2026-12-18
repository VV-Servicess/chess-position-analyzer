//! Chess Position Analyzer — a desktop study board powered by Stockfish.
//!
//! The crate is split into small, testable pieces:
//!
//! * [`position`] / [`fen`] / [`pgn`] — chess rules, FEN parsing, PGN and SAN
//! * [`score`] / [`uci`] — engine score formatting and UCI message parsing
//! * [`engine`] / [`graph`] — background UCI engine process and batch
//!   evaluation of a whole game
//! * [`report`] — move-quality classification and Markdown/HTML reports
//! * [`editor`] — board editor model and FEN validation
//! * [`openings`] / [`explorer`] — local ECO names and the Lichess explorer
//! * [`update`] — verified release update checks and downloads
//! * [`discovery`] — finding installed engines
//! * [`bootstrap`] — automatic, checksum-verified Stockfish installation
//! * [`config`] / [`paths`] / [`diagnostics`] — persistent settings, portable
//!   paths, rotating logs and diagnostics
//! * [`icon`] — embedded application icon
//! * [`app`] — the egui desktop interface

pub mod app;
pub mod bootstrap;
pub mod config;
pub mod diagnostics;
pub mod discovery;
pub mod editor;
pub mod engine;
pub mod explorer;
pub mod fen;
pub mod graph;
pub mod icon;
pub mod openings;
pub mod paths;
pub mod pgn;
pub mod position;
pub mod report;
pub mod score;
pub mod uci;
pub mod update;

/// Application name shown in window titles and messages.
pub const APP_NAME: &str = "Chess Position Analyzer";

/// Application version (from `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
