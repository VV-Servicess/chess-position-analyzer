//! The egui desktop interface.
//!
//! Left: click-to-move board, FEN/PGN controls, move entry and action buttons.
//! Right: evaluation bar, clickable engine lines, PGN move list with
//! navigation, evaluation graph and per-position analysis notes. Top: engine
//! picker (Browse / Rescan / Install) and the Settings dialog. Bottom: status
//! and thinking-time picker.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, Align, Align2, Color32, ComboBox, Context, CursorIcon, Event, FontData,
    FontDefinitions, FontFamily, FontId, Key, Label, Layout, Margin, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, Vec2,
};
use shakmaty::{Color, File, Piece, Rank, Role, Square};

use crate::bootstrap::{spawn_install, BootstrapEvent};
use crate::config::Config;
use crate::discovery::{discover_engines, engine_label, resolve_executable, DiscoveredEngine};
use crate::engine::{
    EngineEvent, EngineHandle, ThinkLimit, DEFAULT_LIMIT_CHOICE, LIMIT_CHOICES, MAX_MULTIPV,
};
use crate::fen::parse_fen;
use crate::graph::{evaluation_value, ply_at_x, spawn_game_evaluation, GraphData, GraphEvent};
use crate::pgn::{game_to_pgn, parse_pgn, PgnGame};
use crate::position::{position_from_fen, variation_san, GameState, PV_PLIES, START_FEN};
use crate::score::Score;
use crate::uci::{InfoUpdate, UciOption};

// --------------------------------------------------------------------------
// Look & feel
// --------------------------------------------------------------------------

const BG: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x20);
const PANEL: Color32 = Color32::from_rgb(0x24, 0x24, 0x2c);
const PANEL_DARK: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x26);
const FG: Color32 = Color32::from_rgb(0xe8, 0xe8, 0xee);
const DIM: Color32 = Color32::from_rgb(0x9b, 0x9b, 0xaa);
const ACCENT: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xff);
const BAD: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);

const HILIGHT: Color32 = Color32::from_rgb(0xf7, 0xf7, 0x69);
const SEL_RING: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xff);
const ARROW: Color32 = Color32::from_rgb(0x3f, 0x7f, 0xd4);

const BOARD_MARGIN: f32 = 20.0;
const PIECE_FONT_FAMILY: &str = "chess";

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BoardPalette {
    key: &'static str,
    name: &'static str,
    light: Color32,
    dark: Color32,
}

const BOARD_PALETTES: [BoardPalette; 5] = [
    BoardPalette {
        key: "brown",
        name: "Brown",
        light: rgb(0xf0, 0xd9, 0xb5),
        dark: rgb(0xb5, 0x88, 0x63),
    },
    BoardPalette {
        key: "green",
        name: "Green",
        light: rgb(0xee, 0xee, 0xd2),
        dark: rgb(0x76, 0x96, 0x56),
    },
    BoardPalette {
        key: "blue",
        name: "Blue",
        light: rgb(0xde, 0xe3, 0xe6),
        dark: rgb(0x7c, 0x9c, 0xb8),
    },
    BoardPalette {
        key: "gray",
        name: "Gray",
        light: rgb(0xe8, 0xe8, 0xe8),
        dark: rgb(0x9a, 0x9a, 0x9a),
    },
    BoardPalette {
        key: "walnut",
        name: "Walnut",
        light: rgb(0xe3, 0xc1, 0x8a),
        dark: rgb(0x8b, 0x5a, 0x2b),
    },
];

fn board_palette(key: &str) -> BoardPalette {
    BOARD_PALETTES
        .iter()
        .copied()
        .find(|p| p.key.eq_ignore_ascii_case(key.trim()))
        .unwrap_or(BOARD_PALETTES[0])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PiecePalette {
    key: &'static str,
    name: &'static str,
    white_fill: Color32,
    white_edge: Color32,
    black_fill: Color32,
    black_edge: Color32,
}

const PIECE_PALETTES: [PiecePalette; 4] = [
    PiecePalette {
        key: "classic",
        name: "Classic",
        white_fill: rgb(0xfb, 0xfb, 0xfb),
        white_edge: rgb(0x5b, 0x53, 0x48),
        black_fill: rgb(0x1b, 0x1b, 0x1b),
        black_edge: rgb(0x0e, 0x0e, 0x0e),
    },
    PiecePalette {
        key: "ivory",
        name: "Ivory",
        white_fill: rgb(0xff, 0xf4, 0xdc),
        white_edge: rgb(0xb8, 0x93, 0x5f),
        black_fill: rgb(0x3a, 0x2c, 0x22),
        black_edge: rgb(0x17, 0x10, 0x0b),
    },
    PiecePalette {
        key: "slate",
        name: "Slate",
        white_fill: rgb(0xee, 0xf4, 0xfb),
        white_edge: rgb(0x51, 0x6a, 0x8a),
        black_fill: rgb(0x28, 0x34, 0x45),
        black_edge: rgb(0x0c, 0x12, 0x1a),
    },
    PiecePalette {
        key: "neon",
        name: "Neon",
        white_fill: rgb(0xd9, 0xf6, 0xff),
        white_edge: rgb(0x39, 0x93, 0xb8),
        black_fill: rgb(0x21, 0x21, 0x3a),
        black_edge: rgb(0x6c, 0x4d, 0xff),
    },
];

fn piece_palette(key: &str) -> PiecePalette {
    PIECE_PALETTES
        .iter()
        .copied()
        .find(|p| p.key.eq_ignore_ascii_case(key.trim()))
        .unwrap_or(PIECE_PALETTES[0])
}

fn is_core_option(name: &str) -> bool {
    ["threads", "hash", "multipv", "syzygypath"]
        .iter()
        .any(|core| name.eq_ignore_ascii_case(core))
}

fn default_option_value(option: &UciOption) -> String {
    option
        .default
        .clone()
        .unwrap_or_else(|| match option.kind.as_str() {
            "check" => "false".to_owned(),
            "spin" => option.min.unwrap_or(0).to_string(),
            "combo" => option.vars.first().cloned().unwrap_or_default(),
            _ => String::new(),
        })
}

/// Lichess analysis board URL for a FEN, oriented from the side to move.
pub fn lichess_analysis_url(fen: &str, white_to_move: bool) -> String {
    let orientation = if white_to_move { "white" } else { "black" };
    format!(
        "https://lichess.org/analysis/{}?color={orientation}",
        fen.trim().replace(' ', "_")
    )
}

// --------------------------------------------------------------------------
// Startup options (from the command line)
// --------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct StartupOptions {
    /// Normalised FEN to open with (if any).
    pub fen: Option<String>,
    /// Explicit engine path / command from `--engine`.
    pub engine: Option<String>,
    /// Overrides the saved setting when given.
    pub threads: Option<u32>,
    pub hash_mb: Option<u32>,
    /// Show the board from Black's side.
    pub flip: bool,
    /// PGN text passed with `--pgn` at startup.
    pub pgn: Option<String>,
}

#[derive(Debug, Clone)]
struct LineData {
    score: Score,
    san: String,
    pv: Vec<String>,
}

#[derive(Debug, Clone)]
struct SettingsDraft {
    threads: u32,
    hash_mb: u32,
    multipv: u32,
    syzygy_path: String,
    board_theme: String,
    piece_theme: String,
    options: BTreeMap<String, String>,
}

const MAX_RESTART_ATTEMPTS: u32 = 3;
const GRAPH_DEPTH: u32 = 12;

// --------------------------------------------------------------------------
// The app
// --------------------------------------------------------------------------

pub struct AnalyzerApp {
    state: GameState,
    fen_text: String,
    status: String,
    status_is_error: bool,

    engines: Vec<DiscoveredEngine>,
    selected_engine: Option<PathBuf>,
    engine: Option<EngineHandle>,
    engine_events: Option<Receiver<EngineEvent>>,
    engine_name: Option<String>,
    engine_ready: bool,
    engine_options: Vec<UciOption>,

    gen: u64,
    lines: Vec<Option<LineData>>,
    best_move: Option<(Square, Square)>,
    thinking: bool,
    depth: Option<u32>,
    nodes: Option<u64>,
    nps: Option<u64>,

    limit_choice: String,
    threads: u32,
    hash_mb: u32,
    multipv: u32,
    config: Config,

    bootstrap_rx: Option<Receiver<BootstrapEvent>>,
    bootstrap_stage: String,
    bootstrap_progress: Option<(u64, Option<u64>)>,
    bootstrap_failed: Option<String>,

    pending_restart: Option<Instant>,
    restart_failures: u32,

    show_settings: bool,
    settings: SettingsDraft,

    pgn_games: Vec<PgnGame>,
    pgn_index: usize,
    pgn_headers: Vec<(String, String)>,

    move_input: String,

    note_fen: String,
    note_text: String,

    graph: Option<GraphData>,
    graph_rx: Option<Receiver<GraphEvent>>,
    graph_progress: (usize, usize),
}

impl AnalyzerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: StartupOptions) -> Self {
        install_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);

        let mut config = Config::load_default();
        config.normalize();
        if let Some(threads) = options.threads.filter(|n| *n > 0) {
            config.threads = threads;
        }
        if let Some(hash_mb) = options.hash_mb.filter(|n| *n > 0) {
            config.hash_mb = hash_mb;
        }
        let flipped = options.flip || config.flipped;
        let pos = options
            .fen
            .as_deref()
            .and_then(|fen| position_from_fen(fen).ok())
            .unwrap_or_else(|| position_from_fen(START_FEN).expect("valid start FEN"));
        let state = GameState::new(pos, flipped);
        let fen_text = state.fen();
        let limit_choice = if ThinkLimit::from_choice(&config.limit_choice).is_some() {
            config.limit_choice.clone()
        } else {
            DEFAULT_LIMIT_CHOICE.to_owned()
        };
        config.limit_choice = limit_choice.clone();
        config.board_theme = board_palette(&config.board_theme).key.to_owned();
        config.piece_theme = piece_palette(&config.piece_theme).key.to_owned();
        let threads = config.threads;
        let hash_mb = config.hash_mb;
        let multipv = config.multipv.clamp(1, MAX_MULTIPV);
        let note_fen = fen_text.clone();
        let note_text = config.notes.get(&note_fen).cloned().unwrap_or_default();

        let mut app = Self {
            state,
            fen_text,
            status: "starting engine...".to_owned(),
            status_is_error: false,
            engines: Vec::new(),
            selected_engine: None,
            engine: None,
            engine_events: None,
            engine_name: None,
            engine_ready: false,
            engine_options: Vec::new(),
            gen: 0,
            lines: vec![None; multipv as usize],
            best_move: None,
            thinking: false,
            depth: None,
            nodes: None,
            nps: None,
            limit_choice,
            threads,
            hash_mb,
            multipv,
            config,
            bootstrap_rx: None,
            bootstrap_stage: String::new(),
            bootstrap_progress: None,
            bootstrap_failed: None,
            pending_restart: None,
            restart_failures: 0,
            show_settings: false,
            settings: SettingsDraft {
                threads,
                hash_mb,
                multipv,
                syzygy_path: String::new(),
                board_theme: String::new(),
                piece_theme: String::new(),
                options: BTreeMap::new(),
            },
            pgn_games: Vec::new(),
            pgn_index: 0,
            pgn_headers: Vec::new(),
            move_input: String::new(),
            note_fen,
            note_text,
            graph: None,
            graph_rx: None,
            graph_progress: (0, 0),
        };

        if let Some(text) = options.pgn.as_deref() {
            app.load_pgn(text);
        }

        let desired = app.refresh_engines(options.engine.as_deref());
        match desired {
            Some(path) => {
                app.start_engine(&path);
            }
            None => app.start_bootstrap(),
        }
        app
    }

    // -- engine selection and lifecycle ----------------------------------

    fn refresh_engines(&mut self, explicit: Option<&str>) -> Option<PathBuf> {
        let (mut engines, _warnings) = discover_engines(explicit);
        let explicit_path =
            explicit.and_then(|spec| resolve_executable(spec, std::env::var_os("PATH").as_deref()));
        let saved = self
            .config
            .engine_path
            .as_ref()
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        if let Some(saved) = &saved {
            if !engines.iter().any(|e| same_file(&e.path, saved)) {
                let insert_at = if explicit_path.is_some() {
                    1.min(engines.len())
                } else {
                    0
                };
                engines.insert(
                    insert_at,
                    DiscoveredEngine {
                        label: engine_label(saved),
                        path: saved.clone(),
                    },
                );
            }
        }
        let desired = explicit_path
            .or(saved)
            .or_else(|| engines.first().map(|e| e.path.clone()));
        self.engines = engines;
        desired
    }

    /// Switch to `path`, remember it in the config, and start it.
    fn start_engine(&mut self, path: &Path) -> bool {
        self.pending_restart = None;
        self.restart_failures = 0;
        self.spawn_engine(path, true)
    }

    /// Spawn the engine process and reset per-engine state. Analysis starts
    /// once the engine reports `uciok` (see [`EngineEvent::Ready`]).
    fn spawn_engine(&mut self, path: &Path, remember: bool) -> bool {
        self.stop_engine();
        self.engine_name = None;
        self.engine_ready = false;
        self.engine_options.clear();
        self.selected_engine = Some(path.to_path_buf());
        self.lines = vec![None; self.multipv as usize];
        self.best_move = None;
        self.depth = None;
        self.nodes = None;
        self.nps = None;
        let path_string = path.to_string_lossy().into_owned();
        match EngineHandle::spawn(path, self.threads, self.hash_mb, self.multipv) {
            Ok((handle, events)) => {
                self.engine = Some(handle);
                self.engine_events = Some(events);
                self.bootstrap_failed = None;
                self.status = "starting engine...".to_owned();
                self.status_is_error = false;
                if remember {
                    self.config.engine_path = Some(path_string);
                    self.save_config();
                }
                true
            }
            Err(message) => {
                self.engine = None;
                self.engine_events = None;
                self.thinking = false;
                self.lines = vec![None; self.multipv as usize];
                self.best_move = None;
                self.status = message;
                self.status_is_error = true;
                // Do not keep a broken engine saved, so the next launch can
                // fall back to another installed engine.
                if remember && self.config.engine_path.as_deref() == Some(path_string.as_str()) {
                    self.config.engine_path = None;
                    self.save_config();
                }
                false
            }
        }
    }

    fn stop_engine(&mut self) {
        self.engine_events = None;
        self.engine_ready = false;
        self.pending_restart = None;
        if let Some(mut handle) = self.engine.take() {
            handle.shutdown();
        }
        self.thinking = false;
    }

    /// Switch to the engine at `path`, remember it, and start analysing.
    fn switch_engine(&mut self, path: PathBuf) {
        self.clear_graph();
        if !self.engines.iter().any(|e| same_file(&e.path, &path)) {
            self.engines.push(DiscoveredEngine {
                label: engine_label(&path),
                path: path.clone(),
            });
        }
        self.selected_engine = Some(path.clone());
        self.start_engine(&path);
    }

    fn rescan_engines(&mut self) {
        let desired = self.refresh_engines(None);
        match desired {
            Some(path) => {
                let same = self
                    .selected_engine
                    .as_ref()
                    .is_some_and(|current| same_file(current, &path));
                if !same || self.engine.is_none() {
                    self.switch_engine(path);
                } else {
                    self.status = format!("Found {} engine(s).", self.engines.len());
                    self.status_is_error = false;
                }
            }
            None => {
                self.stop_engine();
                self.selected_engine = None;
                if self.bootstrap_rx.is_none() {
                    self.start_bootstrap();
                }
            }
        }
    }

    // -- automatic Stockfish installation --------------------------------

    fn start_bootstrap(&mut self) {
        if self.bootstrap_rx.is_some() {
            return;
        }
        self.bootstrap_failed = None;
        self.bootstrap_progress = None;
        self.bootstrap_stage = "Stockfish not found - downloading it automatically...".to_owned();
        self.status = self.bootstrap_stage.clone();
        self.status_is_error = false;
        self.bootstrap_rx = Some(spawn_install());
    }

    fn poll_bootstrap(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.bootstrap_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        let mut finished = false;
        for event in events {
            match event {
                BootstrapEvent::Stage(stage) => {
                    self.bootstrap_stage = stage.clone();
                    self.status = stage;
                    self.status_is_error = false;
                }
                BootstrapEvent::Download { downloaded, total } => {
                    self.bootstrap_progress = Some((downloaded, total));
                    self.status = match total {
                        Some(total) if total > 0 => format!(
                            "Downloading Stockfish... {} / {} MB",
                            format_mb(downloaded),
                            format_mb(total)
                        ),
                        _ => format!("Downloading Stockfish... {} MB", format_mb(downloaded)),
                    };
                    self.status_is_error = false;
                }
                BootstrapEvent::Extracting => {
                    self.bootstrap_progress = None;
                    self.bootstrap_stage = "Extracting Stockfish...".to_owned();
                    self.status = "Extracting Stockfish...".to_owned();
                    self.status_is_error = false;
                }
                BootstrapEvent::Done(path) => {
                    finished = true;
                    self.bootstrap_progress = None;
                    self.bootstrap_failed = None;
                    self.switch_engine(path);
                }
                BootstrapEvent::Failed(message) => {
                    finished = true;
                    self.bootstrap_progress = None;
                    self.bootstrap_failed = Some(message.clone());
                    self.status = format!("Automatic Stockfish install failed: {message}");
                    self.status_is_error = true;
                }
            }
        }
        if finished {
            self.bootstrap_rx = None;
        }
    }

    // -- analysis --------------------------------------------------------

    fn current_limit(&self) -> ThinkLimit {
        ThinkLimit::from_choice(&self.limit_choice).unwrap_or(ThinkLimit::Time(2.0))
    }

    fn request_analysis(&mut self) {
        self.lines = vec![None; self.multipv as usize];
        self.best_move = None;
        if self.state.is_game_over() {
            self.thinking = false;
            self.depth = None;
            self.nodes = None;
            self.nps = None;
            self.status = "Game over - nothing to analyse.".to_owned();
            self.status_is_error = false;
            return;
        }
        let Some(engine) = self.engine.as_ref() else {
            self.thinking = false;
            if self.bootstrap_rx.is_none() && self.bootstrap_failed.is_none() {
                self.status = "Stockfish not found - click Install Stockfish, use Browse..., or set STOCKFISH_PATH."
                    .to_owned();
                self.status_is_error = true;
            }
            return;
        };
        if !self.engine_ready {
            self.thinking = false;
            self.status = "starting engine...".to_owned();
            self.status_is_error = false;
            return;
        }
        self.gen += 1;
        self.thinking = true;
        self.depth = None;
        self.nodes = None;
        self.nps = None;
        self.status = "thinking...".to_owned();
        self.status_is_error = false;
        engine.analyze(self.gen, self.state.fen(), self.current_limit());
    }

    fn poll_engine(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.engine_events {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                EngineEvent::Name(name) => self.engine_name = Some(name),
                EngineEvent::Option(option) => {
                    if !self
                        .engine_options
                        .iter()
                        .any(|existing| existing.name.eq_ignore_ascii_case(&option.name))
                    {
                        self.engine_options.push(option);
                    }
                }
                EngineEvent::Ready => {
                    self.engine_ready = true;
                    self.apply_saved_options();
                    self.request_analysis();
                }
                EngineEvent::Info { gen, info } => {
                    if gen == self.gen {
                        self.apply_info(&info);
                    }
                }
                EngineEvent::SearchFinished { gen } => {
                    if gen == self.gen {
                        self.thinking = false;
                        self.restart_failures = 0;
                    }
                }
                EngineEvent::Exited { message, .. } => {
                    self.handle_engine_exit(&message);
                }
            }
        }
        self.poll_restart();
    }

    fn handle_engine_exit(&mut self, message: &str) {
        self.thinking = false;
        self.engine = None;
        self.engine_events = None;
        self.engine_ready = false;
        self.engine_options.clear();
        self.lines = vec![None; self.multipv as usize];
        self.best_move = None;
        self.restart_failures = self.restart_failures.saturating_add(1);
        if self.selected_engine.is_some() && self.restart_failures <= MAX_RESTART_ATTEMPTS {
            let delay_ms = 300 * self.restart_failures as u64;
            self.pending_restart = Some(Instant::now() + Duration::from_millis(delay_ms));
            self.status = format!(
                "Engine stopped unexpectedly ({message}). Restarting (attempt {}/{})...",
                self.restart_failures, MAX_RESTART_ATTEMPTS
            );
            self.status_is_error = false;
        } else {
            self.pending_restart = None;
            self.status = format!(
                "Engine stopped unexpectedly ({message}). Pick another engine, rescan, or restart the app."
            );
            self.status_is_error = true;
        }
    }

    fn poll_restart(&mut self) {
        let Some(due) = self.pending_restart else {
            return;
        };
        if self.engine.is_some() || Instant::now() < due {
            return;
        }
        self.pending_restart = None;
        let Some(path) = self.selected_engine.clone() else {
            return;
        };
        if self.spawn_engine(&path, false) {
            return;
        }
        // Spawning failed: retry with backoff while attempts remain.
        let error = self.status.clone();
        self.restart_failures = self.restart_failures.saturating_add(1);
        if self.restart_failures <= MAX_RESTART_ATTEMPTS {
            let delay_ms = 300 * self.restart_failures as u64;
            self.pending_restart = Some(Instant::now() + Duration::from_millis(delay_ms));
            self.status = format!(
                "Engine restart failed ({error}). Retrying (attempt {}/{})...",
                self.restart_failures, MAX_RESTART_ATTEMPTS
            );
            self.status_is_error = false;
        } else {
            self.status = format!("Could not restart the engine: {error}");
            self.status_is_error = true;
        }
    }

    /// Push saved Syzygy path and engine-specific options once the engine is
    /// ready and has advertised its option list.
    fn apply_saved_options(&mut self) {
        let saved: Vec<(String, String)> = self
            .config
            .uci_options
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let syzygy = self.config.syzygy_path.clone();
        let option_names: Vec<String> = self
            .engine_options
            .iter()
            .map(|option| option.name.clone())
            .collect();
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        engine.set_option("Threads", &self.threads.to_string());
        engine.set_option("Hash", &self.hash_mb.to_string());
        engine.set_option("MultiPV", &self.multipv.to_string());
        if let Some(path) = syzygy.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            engine.set_option("SyzygyPath", path);
        } else if option_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case("SyzygyPath"))
        {
            engine.set_option("SyzygyPath", "<empty>");
        }
        for (name, value) in &saved {
            if is_core_option(name) {
                continue;
            }
            if option_names
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
            {
                engine.set_option(name, value);
            }
        }
    }

    fn apply_info(&mut self, info: &InfoUpdate) {
        let Some(score) = info.score else { return };
        if info.pv.is_empty() {
            return;
        }
        let index = (info.multipv.max(1) - 1) as usize;
        if index >= self.lines.len() {
            return;
        }
        let san = variation_san(&self.state.pos, &info.pv, PV_PLIES);
        self.lines[index] = Some(LineData {
            score,
            san,
            pv: info.pv.clone(),
        });

        if index == 0 {
            self.best_move = self.state.move_squares(&info.pv[0]);
        }
        if let Some(depth) = info.depth {
            self.depth = Some(depth);
        }
        if let Some(nodes) = info.nodes {
            self.nodes = Some(nodes);
        }
        if let Some(nps) = info.nps {
            self.nps = Some(nps);
        }

        let mut bits = Vec::new();
        if let Some(depth) = self.depth {
            bits.push(format!("depth {depth}"));
        }
        if let Some(nodes) = self.nodes {
            if nodes > 0 {
                bits.push(format!("{:.2}M nodes", nodes as f64 / 1e6));
            }
        }
        if let Some(nps) = self.nps {
            if nps > 0 {
                bits.push(format!("{:.1} Mn/s", nps as f64 / 1e6));
            }
        }
        if !bits.is_empty() {
            self.status = bits.join("  ·  ");
            self.status_is_error = false;
        }
    }

    // -- settings --------------------------------------------------------

    fn open_settings(&mut self) {
        let mut options = BTreeMap::new();
        for option in &self.engine_options {
            if is_core_option(&option.name) {
                continue;
            }
            let value = self
                .config
                .uci_options
                .get(&option.name)
                .cloned()
                .unwrap_or_else(|| default_option_value(option));
            options.insert(option.name.clone(), value);
        }
        self.settings = SettingsDraft {
            threads: self.threads,
            hash_mb: self.hash_mb,
            multipv: self.multipv,
            syzygy_path: self.config.syzygy_path.clone().unwrap_or_default(),
            board_theme: self.config.board_theme.clone(),
            piece_theme: self.config.piece_theme.clone(),
            options,
        };
        self.show_settings = true;
    }

    fn apply_settings(&mut self, draft: SettingsDraft) {
        self.threads = draft.threads.max(1);
        self.hash_mb = draft.hash_mb.max(1);
        self.multipv = draft.multipv.clamp(1, MAX_MULTIPV);
        if self.lines.len() != self.multipv as usize {
            self.lines.resize(self.multipv as usize, None);
        }
        let syzygy = draft.syzygy_path.trim().to_owned();
        self.config.threads = self.threads;
        self.config.hash_mb = self.hash_mb;
        self.config.multipv = self.multipv;
        self.config.syzygy_path = if syzygy.is_empty() {
            None
        } else {
            Some(syzygy)
        };
        self.config.board_theme = board_palette(&draft.board_theme).key.to_owned();
        self.config.piece_theme = piece_palette(&draft.piece_theme).key.to_owned();
        for (name, value) in &draft.options {
            if !is_core_option(name) {
                self.config.uci_options.insert(name.clone(), value.clone());
            }
        }
        self.save_config();

        if self.engine.is_some() && self.engine_ready {
            self.apply_saved_options();
            self.request_analysis();
        } else if !self.status_is_error {
            self.status = "Settings saved.".to_owned();
        }
    }

    // -- board, PGN and timeline actions ---------------------------------

    fn apply_fen_from_entry(&mut self) {
        let outcome = parse_fen(&self.fen_text).and_then(|fen| {
            let pos = position_from_fen(&fen)?;
            Ok((fen, pos))
        });
        match outcome {
            Ok((fen, pos)) => {
                self.state.set_position(pos);
                self.fen_text = fen;
                self.pgn_headers.clear();
                self.clear_graph();
                self.sync_note();
                self.request_analysis();
            }
            Err(message) => {
                self.status = message;
                self.status_is_error = true;
            }
        }
    }

    fn paste_fen(&mut self) {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) => {
                self.fen_text = text.trim().to_owned();
                self.apply_fen_from_entry();
            }
            Err(_) => {
                self.status = "Clipboard is empty or unavailable.".to_owned();
                self.status_is_error = true;
            }
        }
    }

    fn copy_fen(&mut self) {
        let fen = self.state.fen();
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(fen)) {
            Ok(()) => {
                self.status = "FEN copied to clipboard.".to_owned();
                self.status_is_error = false;
            }
            Err(error) => {
                self.status = format!("Could not copy FEN: {error}");
                self.status_is_error = true;
            }
        }
    }

    fn flip_board(&mut self) {
        self.state.flipped = !self.state.flipped;
        self.save_config();
    }

    fn sync_after_navigation(&mut self) {
        self.fen_text = self.state.fen();
        self.sync_note();
        self.request_analysis();
    }

    fn sync_after_new_move(&mut self) {
        self.fen_text = self.state.fen();
        self.clear_graph();
        self.sync_note();
        self.request_analysis();
    }

    fn undo(&mut self) {
        if self.state.undo() {
            self.sync_after_navigation();
        }
    }

    fn redo(&mut self) {
        if self.state.redo() {
            self.sync_after_navigation();
        }
    }

    fn navigate_to(&mut self, ply: usize) {
        if self.state.go_to_ply(ply) {
            self.sync_after_navigation();
        }
    }

    fn jump_start(&mut self) {
        self.navigate_to(0);
    }

    fn jump_end(&mut self) {
        self.navigate_to(self.state.total_plies());
    }

    fn reset_board(&mut self) {
        let pos = position_from_fen(START_FEN).expect("valid start FEN");
        self.state.set_position(pos);
        self.fen_text = self.state.fen();
        self.pgn_headers.clear();
        self.move_input.clear();
        self.clear_graph();
        self.sync_note();
        self.request_analysis();
    }

    fn open_pgn_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Open PGN")
            .add_filter("PGN files", &["pgn"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                self.load_pgn(&text);
            }
            Err(error) => {
                self.status = format!("Could not read {}: {error}", path.display());
                self.status_is_error = true;
            }
        }
    }

    fn paste_pgn(&mut self) {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) => self.load_pgn(&text),
            Err(_) => {
                self.status = "Clipboard is empty or unavailable.".to_owned();
                self.status_is_error = true;
            }
        }
    }

    /// Parse all games in `text` and show the first one.
    fn load_pgn(&mut self, text: &str) {
        match parse_pgn(text) {
            Ok(games) => {
                let count = games.len();
                let first_moves = games.first().map(|g| g.moves.len()).unwrap_or(0);
                self.pgn_games = games;
                self.pgn_index = 0;
                self.move_input.clear();
                self.load_pgn_game(0);
                if count > 1 {
                    self.status =
                        format!("Loaded {count} games from PGN - showing game 1 of {count}.");
                } else {
                    self.status = format!("Loaded PGN game ({first_moves} moves).");
                }
                self.status_is_error = false;
            }
            Err(message) => {
                self.status = format!("Could not read PGN: {message}");
                self.status_is_error = true;
            }
        }
    }

    fn load_pgn_game(&mut self, index: usize) {
        let Some(game) = self.pgn_games.get(index).cloned() else {
            return;
        };
        self.pgn_index = index;
        self.pgn_headers = game.headers.clone();
        self.state = GameState::new(game.start.clone(), self.state.flipped);
        for mv in &game.moves {
            self.state.play_move(mv.mv);
        }
        self.fen_text = self.state.fen();
        self.clear_graph();
        self.sync_note();
        self.request_analysis();
    }

    fn save_pgn_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save PGN")
            .add_filter("PGN files", &["pgn"])
            .set_file_name("game.pgn")
            .save_file()
        else {
            return;
        };
        let pgn = game_to_pgn(&self.state, &self.pgn_headers);
        match std::fs::write(&path, pgn) {
            Ok(()) => {
                self.status = format!("PGN saved to {}.", path.display());
                self.status_is_error = false;
            }
            Err(error) => {
                self.status = format!("Could not save PGN: {error}");
                self.status_is_error = true;
            }
        }
    }

    fn open_on_lichess(&mut self) {
        let url = lichess_analysis_url(&self.state.fen(), self.state.white_to_move());
        match webbrowser::open(&url) {
            Ok(_) => {
                self.status = format!("Opened {url}");
                self.status_is_error = false;
            }
            Err(error) => {
                self.status = format!("Could not open the browser: {error}");
                self.status_is_error = true;
            }
        }
    }

    fn submit_move_input(&mut self) {
        let input = self.move_input.trim().to_owned();
        if input.is_empty() {
            return;
        }
        let mut played_any = false;
        let mut failure = None;
        for token in input.split_whitespace() {
            if self.state.play_input(token) {
                played_any = true;
            } else {
                failure = Some(token.to_owned());
                break;
            }
        }
        self.move_input.clear();
        if played_any {
            self.sync_after_new_move();
        }
        if let Some(token) = failure {
            self.status = format!("Not a legal move in this position: {token}");
            self.status_is_error = true;
        } else if !played_any {
            self.status = "Type a move such as e2e4 or Nf3.".to_owned();
            self.status_is_error = true;
        }
    }

    fn capture_typed(&mut self, typed: &str) {
        for ch in typed.chars() {
            if self.move_input.is_empty() {
                let can_start = (('a'..='h').contains(&ch) && ch != 'f')
                    || matches!(ch, 'N' | 'B' | 'R' | 'Q' | 'K' | 'O');
                if can_start && self.move_input.len() < 10 {
                    self.move_input.push(ch);
                }
            } else {
                let allowed =
                    ch.is_ascii_alphanumeric() || matches!(ch, 'x' | 'X' | '=' | '-' | '+' | '#');
                if allowed && self.move_input.len() < 12 {
                    self.move_input.push(ch);
                }
            }
        }
    }

    fn save_config(&mut self) {
        self.config.limit_choice = self.limit_choice.clone();
        self.config.threads = self.threads;
        self.config.hash_mb = self.hash_mb;
        self.config.multipv = self.multipv;
        self.config.flipped = self.state.flipped;
        let _ = self.config.save_default();
    }

    fn sync_note(&mut self) {
        let fen = self.state.fen();
        if self.note_fen != fen {
            self.note_fen = fen;
            self.note_text = self
                .config
                .notes
                .get(&self.note_fen)
                .cloned()
                .unwrap_or_default();
        }
    }

    fn clear_graph(&mut self) {
        self.graph = None;
        self.graph_rx = None;
        self.graph_progress = (0, 0);
    }

    fn start_graph_eval(&mut self) {
        if self.graph_rx.is_some() {
            return;
        }
        if self.state.total_plies() == 0 {
            self.status = "Play or import some moves first.".to_owned();
            self.status_is_error = true;
            return;
        }
        let Some(path) = self
            .selected_engine
            .clone()
            .filter(|_| self.engine.is_some() && self.engine_ready)
        else {
            self.status = "Start an engine before evaluating the game.".to_owned();
            self.status_is_error = true;
            return;
        };
        let fens = self.state.position_fens();
        let white_to_move: Vec<bool> = (0..fens.len())
            .map(|ply| self.state.white_to_move_at(ply))
            .collect();
        self.graph = Some(GraphData::new(white_to_move));
        self.graph_progress = (0, fens.len());
        self.graph_rx = Some(spawn_game_evaluation(
            &path,
            fens,
            self.threads,
            self.hash_mb,
            GRAPH_DEPTH,
        ));
        self.status = "Evaluating game for the graph...".to_owned();
        self.status_is_error = false;
    }

    fn poll_graph(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.graph_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                GraphEvent::Progress { done, total } => self.graph_progress = (done, total),
                GraphEvent::Score { ply, score } => {
                    if let Some(graph) = self.graph.as_mut() {
                        if ply < graph.scores.len() {
                            graph.scores[ply] = Some(score);
                        }
                    }
                }
                GraphEvent::Done => {
                    if let Some(graph) = self.graph.as_mut() {
                        graph.complete = true;
                    }
                    self.graph_rx = None;
                    self.status = "Game evaluation complete.".to_owned();
                    self.status_is_error = false;
                }
                GraphEvent::Failed(message) => {
                    self.graph_rx = None;
                    self.graph = None;
                    self.status = format!("Game evaluation failed: {message}");
                    self.status_is_error = true;
                }
            }
        }
    }

    // -- keyboard --------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if self.show_settings {
            return;
        }
        let wants_keyboard = ctx.egui_wants_keyboard_input();
        if wants_keyboard {
            return;
        }
        let (escape, flip, backspace, paste, enter, left, right, home, end, typed) =
            ctx.input(|i| {
                let mut typed = String::new();
                for event in &i.events {
                    if let Event::Text(text) = event {
                        typed.push_str(text);
                    }
                }
                (
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::F),
                    i.key_pressed(Key::Backspace),
                    i.modifiers.command && i.key_pressed(Key::V),
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::ArrowLeft),
                    i.key_pressed(Key::ArrowRight),
                    i.key_pressed(Key::Home),
                    i.key_pressed(Key::End),
                    typed,
                )
            });
        if paste {
            self.paste_fen();
            return;
        }
        if escape {
            if !self.move_input.is_empty() {
                self.move_input.clear();
            } else {
                self.state.clear_selection();
            }
            return;
        }
        if flip && self.move_input.is_empty() {
            self.flip_board();
            return;
        }
        if backspace {
            if !self.move_input.is_empty() {
                self.move_input.pop();
            } else {
                self.undo();
            }
            return;
        }
        if enter {
            if !self.move_input.is_empty() {
                self.submit_move_input();
            }
            return;
        }
        if left {
            self.undo();
        }
        if right {
            self.redo();
        }
        if home {
            self.jump_start();
        }
        if end {
            self.jump_end();
        }
        if !typed.is_empty() {
            self.capture_typed(&typed);
        }
    }

    // -- drawing: top bar ------------------------------------------------

    fn draw_engine_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Engine").strong());
            let selected_text = match &self.selected_engine {
                Some(path) => self
                    .engines
                    .iter()
                    .find(|e| same_file(&e.path, path))
                    .map(|e| e.label.clone())
                    .unwrap_or_else(|| engine_label(path)),
                None => {
                    if self.bootstrap_rx.is_some() {
                        "Installing Stockfish...".to_owned()
                    } else {
                        "No engine".to_owned()
                    }
                }
            };

            let mut chosen: Option<PathBuf> = None;
            ui.add_enabled_ui(!self.engines.is_empty(), |ui| {
                ComboBox::from_id_salt("engine_selector")
                    .selected_text(selected_text)
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for engine in &self.engines {
                            let selected = self
                                .selected_engine
                                .as_ref()
                                .is_some_and(|path| same_file(path, &engine.path));
                            if ui.selectable_label(selected, &engine.label).clicked() {
                                chosen = Some(engine.path.clone());
                            }
                        }
                    });
            });
            if let Some(path) = chosen {
                let already_selected = self
                    .selected_engine
                    .as_ref()
                    .is_some_and(|current| same_file(current, &path));
                if !already_selected {
                    self.switch_engine(path);
                }
            }

            if ui
                .button("Browse...")
                .on_hover_text("Choose any UCI engine executable")
                .clicked()
            {
                let dialog = rfd::FileDialog::new().set_title("Choose a chess engine");
                let dialog = if cfg!(windows) {
                    dialog.add_filter("Executables", &["exe", "bat", "cmd"])
                } else {
                    dialog
                };
                if let Some(path) = dialog.pick_file() {
                    self.switch_engine(path);
                }
            }

            if ui
                .button("Rescan")
                .on_hover_text("Look for installed engines again")
                .clicked()
            {
                self.rescan_engines();
            }

            let installing = self.bootstrap_rx.is_some();
            let show_install =
                installing || self.engines.is_empty() || self.bootstrap_failed.is_some();
            if show_install {
                let label = if self.bootstrap_failed.is_some() {
                    "Retry download"
                } else {
                    "Install Stockfish"
                };
                ui.add_enabled_ui(!installing, |ui| {
                    if ui
                        .button(label)
                        .on_hover_text(
                            "Download the latest official Stockfish release and verify its SHA-256",
                        )
                        .clicked()
                    {
                        self.start_bootstrap();
                    }
                });
            }
            if installing {
                ui.spinner();
                let progress = match self.bootstrap_progress {
                    Some((downloaded, Some(total))) if total > 0 => {
                        format!("{} / {} MB", format_mb(downloaded), format_mb(total))
                    }
                    Some((downloaded, _)) => format!("{} MB", format_mb(downloaded)),
                    None => self.bootstrap_stage.clone(),
                };
                ui.label(RichText::new(progress).color(DIM));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Settings")
                    .on_hover_text(
                        "Threads, hash, MultiPV, Syzygy tablebases, engine options and themes",
                    )
                    .clicked()
                {
                    self.open_settings();
                }
                ui.label(
                    RichText::new(format!(
                        "{} threads · {} MB hash · MultiPV {}",
                        self.threads, self.hash_mb, self.multipv
                    ))
                    .color(DIM)
                    .size(12.0),
                );
            });
        });
    }

    // -- drawing: board --------------------------------------------------

    fn draw_board(&mut self, ui: &mut Ui, sq: f32) {
        let board_px = sq * 8.0 + BOARD_MARGIN * 2.0;
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(board_px), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);

        if response.clicked() {
            if let Some(pointer) = response.interact_pointer_pos() {
                let origin = rect.min + Vec2::splat(BOARD_MARGIN);
                if let Some(square) = square_at(pointer, origin, sq, self.state.flipped) {
                    if self.state.click(square).is_some() {
                        self.sync_after_new_move();
                    }
                }
            }
        }

        let palette = board_palette(&self.config.board_theme);
        let pieces = piece_palette(&self.config.piece_theme);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, PANEL_DARK);
        let origin = rect.min + Vec2::splat(BOARD_MARGIN);
        let flipped = self.state.flipped;

        // Squares.
        for row in 0..8 {
            for col in 0..8 {
                let min = origin + Vec2::new(col as f32 * sq, row as f32 * sq);
                let square_rect = Rect::from_min_size(min, Vec2::splat(sq));
                let dark = (row + col) % 2 == 1;
                painter.rect_filled(
                    square_rect,
                    0.0,
                    if dark { palette.dark } else { palette.light },
                );
            }
        }

        // Coordinates around the board.
        let coord_font = FontId::proportional((sq * 0.17).clamp(9.0, 12.0));
        for i in 0..8u32 {
            let file_char = if flipped {
                (b'h' - i as u8) as char
            } else {
                (b'a' + i as u8) as char
            };
            let letter = file_char.to_string();
            let x = origin.x + (i as f32 + 0.5) * sq;
            painter.text(
                pos2(x, rect.min.y + BOARD_MARGIN * 0.5),
                Align2::CENTER_CENTER,
                &letter,
                coord_font.clone(),
                DIM,
            );
            painter.text(
                pos2(x, rect.max.y - BOARD_MARGIN * 0.5),
                Align2::CENTER_CENTER,
                &letter,
                coord_font.clone(),
                DIM,
            );

            let rank_number = if flipped { i + 1 } else { 8 - i };
            let number = rank_number.to_string();
            let y = origin.y + (i as f32 + 0.5) * sq;
            painter.text(
                pos2(rect.min.x + BOARD_MARGIN * 0.5, y),
                Align2::CENTER_CENTER,
                &number,
                coord_font.clone(),
                DIM,
            );
            painter.text(
                pos2(rect.max.x - BOARD_MARGIN * 0.5, y),
                Align2::CENTER_CENTER,
                &number,
                coord_font.clone(),
                DIM,
            );
        }

        // Last move highlight.
        if let Some((from, to)) = self.state.last_move {
            for square in [from, to] {
                tint_square(&painter, square, origin, sq, flipped, HILIGHT);
            }
        }

        // Selected square.
        if let Some(selected) = self.state.selected {
            tint_square(&painter, selected, origin, sq, flipped, SEL_RING);
        }

        // Legal move hints.
        if let Some(selected) = self.state.selected {
            for target in self.state.legal_targets(selected) {
                let center = square_center(target.to, origin, sq, flipped);
                if target.is_capture {
                    painter.circle_stroke(center, sq * 0.5 - 3.0, Stroke::new(3.0, ACCENT));
                } else {
                    painter.circle_filled(center, (sq * 0.11).max(4.0), ACCENT);
                }
            }
        }

        // Pieces.
        let piece_font = FontId::new(sq * 0.74, FontFamily::Name(PIECE_FONT_FAMILY.into()));
        for index in 0..64u32 {
            let square = Square::new(index);
            let Some(piece) = self.state.piece_at(square) else {
                continue;
            };
            let center = square_center(square, origin, sq, flipped);
            let glyph = piece_glyph(piece);
            let (fill, edge) = if piece.color == Color::White {
                (pieces.white_fill, pieces.white_edge)
            } else {
                (pieces.black_fill, pieces.black_edge)
            };
            painter.text(
                center + Vec2::new(1.0, 2.0),
                Align2::CENTER_CENTER,
                glyph,
                piece_font.clone(),
                edge,
            );
            painter.text(
                center,
                Align2::CENTER_CENTER,
                glyph,
                piece_font.clone(),
                fill,
            );
        }

        // Best-move arrow.
        if let Some((from, to)) = self.best_move {
            let start = square_center(from, origin, sq, flipped);
            let end = square_center(to, origin, sq, flipped);
            draw_arrow(&painter, start, end, sq);
        }
    }

    // -- drawing: evaluation, moves, graph and notes panel ---------------

    fn draw_eval_panel(&mut self, ui: &mut Ui, panel_height: f32) {
        ScrollArea::vertical()
            .id_salt("right_panel_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.draw_eval_contents(ui, panel_height);
            });
    }

    fn draw_eval_contents(&mut self, ui: &mut Ui, panel_height: f32) {
        self.draw_eval_section(ui, panel_height);
        ui.add_space(6.0);
        self.draw_moves_section(ui);
        ui.add_space(6.0);
        self.draw_graph_section(ui);
        ui.add_space(6.0);
        self.draw_notes_section(ui);
    }

    fn draw_eval_section(&mut self, ui: &mut Ui, panel_height: f32) {
        let white_to_move = self.state.white_to_move();
        let game_over = self.state.is_game_over();
        let top_score = self
            .lines
            .first()
            .and_then(|line| line.as_ref())
            .map(|line| line.score);
        let eval_text = if game_over {
            String::new()
        } else {
            top_score
                .map(|score| score.format_white(white_to_move))
                .unwrap_or_else(|| "+0.00".to_owned())
        };

        ui.horizontal(|ui| {
            ui.label(RichText::new("Evaluation").strong().size(16.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(eval_text).color(ACCENT).strong().size(16.0));
            });
        });
        ui.add_space(6.0);

        let body_height = (panel_height * 0.27).clamp(150.0, 195.0);
        let available_width = ui.available_width().max(220.0);
        let line_width = (available_width - 36.0).max(150.0);
        let mut play_pv: Option<Vec<String>> = None;
        ui.horizontal_top(|ui| {
            // Evaluation bar.
            let (bar_rect, _) =
                ui.allocate_exact_size(Vec2::new(24.0, body_height), Sense::hover());
            let painter = ui.painter_at(bar_rect);
            painter.rect_filled(bar_rect, 2.0, rgb(0x10, 0x10, 0x14));
            let inner = bar_rect.shrink(2.0);
            let share = top_score
                .map(|score| score.white_share(white_to_move))
                .unwrap_or(0.5)
                .clamp(0.02, 0.98);
            let white_height = inner.height() * share;
            let white_rect =
                Rect::from_min_max(pos2(inner.min.x, inner.max.y - white_height), inner.max);
            painter.rect_filled(white_rect, 1.0, rgb(0xf2, 0xf2, 0xf2));
            painter.line_segment(
                [
                    pos2(bar_rect.min.x, white_rect.min.y),
                    pos2(bar_rect.max.x, white_rect.min.y),
                ],
                Stroke::new(2.0, ACCENT),
            );

            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(line_width);
                for (i, line) in self.lines.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}.", i + 1)).color(DIM).monospace());
                        match line {
                            Some(line) => {
                                let score = line.score.format_white(white_to_move);
                                let text = wrap_pv(&score, &line.san, line_width);
                                let response = ui
                                    .add(
                                        Label::new(RichText::new(text).color(FG).monospace())
                                            .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text("Click to play the first move of this line");
                                if response.clicked() {
                                    play_pv = Some(line.pv.clone());
                                }
                            }
                            None => {
                                ui.label(
                                    RichText::new("waiting for engine...")
                                        .color(DIM)
                                        .monospace(),
                                );
                            }
                        }
                    });
                    ui.add_space(6.0);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);

                let name = self
                    .engine_name
                    .clone()
                    .or_else(|| self.selected_engine.as_ref().map(|path| engine_label(path)))
                    .unwrap_or_else(|| "engine not found".to_owned());
                ui.label(
                    RichText::new(format!(
                        "{name}  ·  {} threads  ·  {} MB hash  ·  MultiPV {}",
                        self.threads, self.hash_mb, self.multipv
                    ))
                    .color(DIM)
                    .size(11.5),
                );
                ui.label(
                    RichText::new(
                        "click a piece, then a square, to explore · click a line to play its first move",
                    )
                    .color(DIM)
                    .size(11.5),
                );
            });
        });

        if let Some(pv) = play_pv {
            match self.state.pv_first_move(&pv) {
                Some(mv) => {
                    if self.state.play_move(mv) {
                        self.sync_after_new_move();
                    }
                }
                None => {
                    self.status =
                        "The first move of that line is not legal in this position.".to_owned();
                    self.status_is_error = true;
                }
            }
        }
    }

    fn draw_moves_section(&mut self, ui: &mut Ui) {
        ui.separator();
        let total = self.state.total_plies();
        let current = self.state.ply();
        let can_back = self.state.can_undo();
        let can_fwd = self.state.can_redo();
        let mut go_start = false;
        let mut step_back = false;
        let mut step_fwd = false;
        let mut go_end = false;

        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Moves ({total})")).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(can_fwd, |ui| {
                    if ui
                        .small_button(">|")
                        .on_hover_text("Go to the end (End)")
                        .clicked()
                    {
                        go_end = true;
                    }
                    if ui
                        .small_button(">")
                        .on_hover_text("Forward one move (Right arrow)")
                        .clicked()
                    {
                        step_fwd = true;
                    }
                });
                ui.add_enabled_ui(can_back, |ui| {
                    if ui
                        .small_button("<")
                        .on_hover_text("Back one move (Left arrow)")
                        .clicked()
                    {
                        step_back = true;
                    }
                    if ui
                        .small_button("|<")
                        .on_hover_text("Go to the start (Home)")
                        .clicked()
                    {
                        go_start = true;
                    }
                });
            });
        });
        if go_start {
            self.jump_start();
        } else if step_back {
            self.undo();
        } else if step_fwd {
            self.redo();
        } else if go_end {
            self.jump_end();
        }

        if self.pgn_games.len() > 1 {
            let mut choice = self.pgn_index;
            let labels: Vec<String> = self
                .pgn_games
                .iter()
                .enumerate()
                .map(|(i, game)| format!("{}. {}", i + 1, game.label()))
                .collect();
            let width = ui.available_width().max(160.0);
            let selected = labels
                .get(choice)
                .map(|label| truncate_chars(label, 44))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(RichText::new("PGN").color(DIM));
                let combo_width = (ui.available_width() - 4.0).min(width).max(120.0);
                ComboBox::from_id_salt("pgn_game_selector")
                    .selected_text(selected)
                    .width(combo_width)
                    .show_ui(ui, |ui| {
                        for (i, label) in labels.iter().enumerate() {
                            ui.selectable_value(&mut choice, i, label);
                        }
                    });
            });
            if choice != self.pgn_index {
                self.load_pgn_game(choice);
            }
        }

        let moves: Vec<String> = self
            .state
            .move_list()
            .iter()
            .map(|record| record.san.clone())
            .collect();
        let start_white = self.state.start_white_to_move();
        let start_fullmove = self.state.start_fullmove();
        let mut clicked: Option<usize> = None;
        ScrollArea::vertical()
            .id_salt("moves_scroll")
            .max_height(110.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if moves.is_empty() {
                    ui.label(
                        RichText::new("No moves yet - play a move, import a PGN, or load a game.")
                            .color(DIM)
                            .size(12.0),
                    );
                    return;
                }
                let mut number = start_fullmove;
                let mut white = start_white;
                ui.horizontal_wrapped(|ui| {
                    for (i, san) in moves.iter().enumerate() {
                        let ply = i + 1;
                        if white {
                            ui.label(RichText::new(format!("{number}.")).color(DIM).monospace());
                        } else if i == 0 {
                            ui.label(RichText::new(format!("{number}...")).color(DIM).monospace());
                        }
                        if ui
                            .selectable_label(current == ply, RichText::new(san).monospace())
                            .clicked()
                        {
                            clicked = Some(ply);
                        }
                        if white {
                            white = false;
                        } else {
                            white = true;
                            number += 1;
                        }
                    }
                });
            });
        if let Some(ply) = clicked {
            self.navigate_to(ply);
        }

        if !self.pgn_headers.is_empty() {
            let summary = pgn_header_summary(&self.pgn_headers);
            if !summary.is_empty() {
                ui.add(Label::new(RichText::new(summary).color(DIM).size(11.5)).truncate());
            }
        }
    }

    fn draw_graph_section(&mut self, ui: &mut Ui) {
        ui.separator();
        let mut start_eval = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Evaluation graph").strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.graph_rx.is_some() {
                    ui.spinner();
                    let (done, total) = self.graph_progress;
                    ui.label(
                        RichText::new(format!("{done}/{total}"))
                            .color(DIM)
                            .size(11.5),
                    );
                } else {
                    let enabled =
                        self.engine.is_some() && self.engine_ready && self.state.total_plies() > 0;
                    let label = if self.graph.is_some() {
                        "Re-evaluate"
                    } else {
                        "Evaluate game"
                    };
                    if ui
                        .add_enabled(enabled, egui::Button::new(label))
                        .on_hover_text("Evaluate every move with the selected engine (depth 12)")
                        .clicked()
                    {
                        start_eval = true;
                    }
                }
            });
        });
        if start_eval {
            self.start_graph_eval();
        }
        if self.graph.is_some() {
            self.draw_graph(ui);
        } else if self.graph_rx.is_some() {
            ui.label(
                RichText::new("Evaluating the game...")
                    .color(DIM)
                    .size(11.5),
            );
        } else {
            ui.label(
                RichText::new("Evaluate the whole game to plot its evaluation.")
                    .color(DIM)
                    .size(11.5),
            );
        }
    }

    fn draw_graph(&mut self, ui: &mut Ui) {
        let clicked_ply = {
            let Some(graph) = self.graph.as_ref() else {
                return;
            };
            let total = graph.scores.len().saturating_sub(1);
            let width = ui.available_width().max(120.0);
            let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 92.0), Sense::click());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, PANEL_DARK);
            let inner = rect.shrink2(Vec2::new(6.0, 6.0));
            let mid_y = inner.center().y;
            painter.line_segment(
                [pos2(inner.min.x, mid_y), pos2(inner.max.x, mid_y)],
                Stroke::new(1.0, rgb(0x44, 0x44, 0x55)),
            );
            painter.text(
                pos2(inner.min.x + 2.0, inner.min.y + 1.0),
                Align2::LEFT_TOP,
                "White",
                FontId::proportional(9.0),
                DIM,
            );
            painter.text(
                pos2(inner.min.x + 2.0, inner.max.y - 1.0),
                Align2::LEFT_BOTTOM,
                "Black",
                FontId::proportional(9.0),
                DIM,
            );
            let point = |ply: usize, score: Score| -> Pos2 {
                let x = if total == 0 {
                    inner.center().x
                } else {
                    inner.min.x + (ply as f32 / total as f32) * inner.width()
                };
                let y = mid_y - evaluation_value(score) * (inner.height() * 0.5 - 3.0);
                pos2(x, y)
            };
            let mut previous: Option<Pos2> = None;
            for ply in 0..=total {
                match graph.white_score(ply) {
                    Some(score) => {
                        let p = point(ply, score);
                        if let Some(prev) = previous {
                            painter.line_segment([prev, p], Stroke::new(1.8, ACCENT));
                        }
                        previous = Some(p);
                    }
                    None => previous = None,
                }
            }
            let current = self.state.ply().min(total);
            let cursor_x = if total == 0 {
                inner.center().x
            } else {
                inner.min.x + (current as f32 / total as f32) * inner.width()
            };
            painter.line_segment(
                [pos2(cursor_x, inner.min.y), pos2(cursor_x, inner.max.y)],
                Stroke::new(1.0, HILIGHT),
            );
            if let Some(score) = graph.white_score(current) {
                painter.circle_filled(point(current, score), 3.4, Color32::WHITE);
            }
            let hover = response
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Click to jump to a move");
            if hover.clicked() {
                hover
                    .interact_pointer_pos()
                    .map(|p| ply_at_x(p.x, inner.min.x, inner.width(), total))
            } else {
                None
            }
        };
        if let Some(ply) = clicked_ply {
            self.navigate_to(ply);
        }
    }

    fn draw_notes_section(&mut self, ui: &mut Ui) {
        ui.separator();
        self.sync_note();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Analysis notes").strong());
            ui.label(
                RichText::new("saved for this position")
                    .color(DIM)
                    .size(11.0),
            );
        });
        let response = ui.add(
            TextEdit::multiline(&mut self.note_text)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("Ideas, plans, engine observations..."),
        );
        if response.changed() {
            if self.note_text.trim().is_empty() {
                self.config.notes.remove(&self.note_fen);
            } else {
                self.config
                    .notes
                    .insert(self.note_fen.clone(), self.note_text.clone());
            }
            let _ = self.config.save_default();
        }
    }

    // -- drawing: settings window ----------------------------------------

    fn draw_settings_window(&mut self, ctx: &Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        let mut apply = false;
        let mut button_pressed: Option<String> = None;
        let options = self.engine_options.clone();
        let has_engine = self.engine.is_some();
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(470.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let draft = &mut self.settings;
                ui.label(RichText::new("Search and engine").strong());
                ui.add_space(4.0);
                egui::Grid::new("settings_core_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Threads");
                        ui.add(egui::DragValue::new(&mut draft.threads).range(1..=256).speed(1));
                        ui.end_row();

                        ui.label("Hash (MB)");
                        ui.add(egui::DragValue::new(&mut draft.hash_mb).range(16..=65536).speed(16));
                        ui.end_row();

                        ui.label("MultiPV");
                        ui.add(egui::Slider::new(&mut draft.multipv, 1..=MAX_MULTIPV));
                        ui.end_row();

                        ui.label("SyzygyPath");
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut draft.syzygy_path)
                                    .desired_width(250.0)
                                    .hint_text("Folder with tablebase files (optional)"),
                            );
                            if ui.button("Browse…").clicked() {
                                if let Some(dir) = rfd::FileDialog::new()
                                    .set_title("Choose Syzygy tablebase folder")
                                    .pick_folder()
                                {
                                    draft.syzygy_path = dir.to_string_lossy().into_owned();
                                }
                            }
                        });
                        ui.end_row();

                        ui.label("Board theme");
                        ComboBox::from_id_salt("settings_board_theme")
                            .selected_text(board_palette(&draft.board_theme).name)
                            .show_ui(ui, |ui| {
                                for palette in BOARD_PALETTES {
                                    ui.selectable_value(
                                        &mut draft.board_theme,
                                        palette.key.to_owned(),
                                        palette.name,
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label("Piece style");
                        ComboBox::from_id_salt("settings_piece_theme")
                            .selected_text(piece_palette(&draft.piece_theme).name)
                            .show_ui(ui, |ui| {
                                for palette in PIECE_PALETTES {
                                    ui.selectable_value(
                                        &mut draft.piece_theme,
                                        palette.key.to_owned(),
                                        palette.name,
                                    );
                                }
                            });
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                let extra: Vec<&UciOption> = options
                    .iter()
                    .filter(|option| !is_core_option(&option.name))
                    .collect();
                if extra.is_empty() {
                    ui.label(
                        RichText::new(if has_engine {
                            "This engine did not report any extra UCI options."
                        } else {
                            "Start an engine to list its UCI options."
                        })
                        .color(DIM)
                        .size(12.0),
                    );
                } else {
                    ui.label(RichText::new("Engine options").strong());
                    ui.label(
                        RichText::new(
                            "Engine-specific UCI options reported by the running engine. Button options are triggered immediately.",
                        )
                        .color(DIM)
                        .size(11.0),
                    );
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("settings_engine_options_scroll")
                        .max_height(300.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            egui::Grid::new("settings_engine_options")
                                .num_columns(2)
                                .spacing([12.0, 6.0])
                                .show(ui, |ui| {
                                    for opt in extra {
                                        ui.label(&opt.name);
                                        if opt.kind == "button" {
                                            if ui.button("Press").clicked() {
                                                button_pressed = Some(opt.name.clone());
                                            }
                                            ui.end_row();
                                            continue;
                                        }
                                        let entry = draft
                                            .options
                                            .entry(opt.name.clone())
                                            .or_insert_with(|| default_option_value(opt));
                                        match opt.kind.as_str() {
                                            "check" => {
                                                let mut checked =
                                                    entry.eq_ignore_ascii_case("true");
                                                if ui.checkbox(&mut checked, "").changed() {
                                                    *entry = checked.to_string();
                                                }
                                            }
                                            "spin" => {
                                                let min = opt.min.unwrap_or(0);
                                                let max = opt
                                                    .max
                                                    .unwrap_or(min.saturating_add(10_000))
                                                    .max(min);
                                                let parsed = entry
                                                    .parse::<i64>()
                                                    .ok()
                                                    .or_else(|| {
                                                        opt.default
                                                            .as_deref()
                                                            .and_then(|d| d.parse().ok())
                                                    })
                                                    .unwrap_or(min);
                                                let mut value = parsed.clamp(min, max);
                                                if ui
                                                    .add(
                                                        egui::DragValue::new(&mut value)
                                                            .range(min..=max),
                                                    )
                                                    .changed()
                                                {
                                                    *entry = value.to_string();
                                                }
                                            }
                                            "combo" if !opt.vars.is_empty() => {
                                                let mut current = entry.clone();
                                                let salt = format!("settings_opt_{}", opt.name);
                                                ComboBox::from_id_salt(salt.as_str())
                                                    .selected_text(current.clone())
                                                    .show_ui(ui, |ui| {
                                                        for var in &opt.vars {
                                                            ui.selectable_value(
                                                                &mut current,
                                                                var.clone(),
                                                                var,
                                                            );
                                                        }
                                                    });
                                                if current != *entry {
                                                    *entry = current;
                                                }
                                            }
                                            _ => {
                                                ui.add(
                                                    TextEdit::singleline(entry)
                                                        .desired_width(210.0),
                                                );
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Apply").strong()).clicked() {
                        apply = true;
                    }
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                    ui.label(
                        RichText::new("Apply sends changes to the engine and saves them.")
                            .color(DIM)
                            .size(11.0),
                    );
                });
            });

        if !open || close_clicked {
            self.show_settings = false;
        }
        if let Some(name) = button_pressed {
            if self.engine.is_some() && self.engine_ready {
                if let Some(engine) = self.engine.as_ref() {
                    engine.press_button(&name);
                }
                self.request_analysis();
            }
        }
        if apply {
            let draft = self.settings.clone();
            self.apply_settings(draft);
        }
    }

    // -- drawing: full window --------------------------------------------

    fn draw_ui(&mut self, root: &mut Ui) {
        egui::Panel::top("engine_bar")
            .frame(
                egui::Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(root, |ui| {
                self.draw_engine_bar(ui);
            });

        egui::Panel::bottom("status_bar")
            .frame(
                egui::Frame::NONE
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(root, |ui| {
                let mut new_limit: Option<String> = None;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut choice = self.limit_choice.clone();
                    ComboBox::from_id_salt("limit_selector")
                        .selected_text(choice.clone())
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for option in LIMIT_CHOICES {
                                ui.selectable_value(&mut choice, option.to_owned(), option);
                            }
                        });
                    ui.label(RichText::new("think for").color(DIM));
                    if choice != self.limit_choice {
                        new_limit = Some(choice);
                    }
                    let color = if self.status_is_error { BAD } else { DIM };
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            Label::new(RichText::new(&self.status).color(color).size(12.5))
                                .truncate(),
                        )
                        .on_hover_text(self.status.clone());
                    });
                });
                if let Some(choice) = new_limit {
                    self.limit_choice = choice;
                    self.save_config();
                    self.request_analysis();
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG)
                    .inner_margin(Margin::symmetric(14, 12)),
            )
            .show(root, |ui| {
                let available = ui.available_size();
                let square = ((available.y - 190.0) / 8.0).floor().clamp(34.0, 64.0);
                let board_px = square * 8.0 + BOARD_MARGIN * 2.0;

                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(board_px, available.y),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(board_px);
                            self.draw_board(ui, square);
                            ui.add_space(8.0);

                            let fen_response = ui.add(
                                TextEdit::singleline(&mut self.fen_text)
                                    .font(TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .hint_text(
                                        "Paste a FEN or Lichess analysis URL and press Enter",
                                    ),
                            );
                            if fen_response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                            {
                                self.apply_fen_from_entry();
                            }
                            ui.add_space(4.0);

                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Paste FEN").clicked() {
                                    self.paste_fen();
                                }
                                if ui.button("Copy FEN").clicked() {
                                    self.copy_fen();
                                }
                                if ui.button("Flip").on_hover_text("Shortcut: F").clicked() {
                                    self.flip_board();
                                }
                                if ui
                                    .button("Undo")
                                    .on_hover_text("Shortcut: Backspace or Left arrow")
                                    .clicked()
                                {
                                    self.undo();
                                }
                                if ui
                                    .button("Redo")
                                    .on_hover_text("Shortcut: Right arrow")
                                    .clicked()
                                {
                                    self.redo();
                                }
                                if ui.button("New game").clicked() {
                                    self.reset_board();
                                }
                            });
                            ui.add_space(2.0);

                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button("Open PGN…")
                                    .on_hover_text("Open a PGN file (supports multiple games)")
                                    .clicked()
                                {
                                    self.open_pgn_file();
                                }
                                if ui
                                    .button("Paste PGN")
                                    .on_hover_text("Load PGN text from the clipboard")
                                    .clicked()
                                {
                                    self.paste_pgn();
                                }
                                if ui
                                    .button("Save PGN…")
                                    .on_hover_text("Export the current moves as a PGN file")
                                    .clicked()
                                {
                                    self.save_pgn_file();
                                }
                                if ui
                                    .button("Open on Lichess")
                                    .on_hover_text(
                                        "Open this position in the Lichess analysis board",
                                    )
                                    .clicked()
                                {
                                    self.open_on_lichess();
                                }
                            });
                            ui.add_space(2.0);

                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Move").color(DIM));
                                let response = ui.add(
                                    TextEdit::singleline(&mut self.move_input)
                                        .font(TextStyle::Monospace)
                                        .desired_width(130.0)
                                        .hint_text("e2e4 or Nf3"),
                                );
                                if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                                {
                                    self.submit_move_input();
                                }
                                ui.label(
                                    RichText::new("type moves on the board, Enter to play")
                                        .color(DIM)
                                        .size(11.0),
                                );
                            });
                        },
                    );

                    ui.add_space(12.0);

                    let right_width = (available.x - board_px - 12.0).max(280.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_width, available.y),
                        Layout::top_down(Align::Min),
                        |ui| {
                            egui::Frame::NONE
                                .fill(PANEL)
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_min_size(Vec2::new(
                                        right_width - 24.0,
                                        available.y - 24.0,
                                    ));
                                    self.draw_eval_panel(ui, available.y - 24.0);
                                });
                        },
                    );
                });
            });
    }
}

impl eframe::App for AnalyzerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_bootstrap();
        self.poll_engine();
        self.poll_graph();
        self.handle_shortcuts(&ctx);
        self.draw_ui(ui);
        self.draw_settings_window(&ctx);
        // The engine runs on background threads, so poll for new analysis.
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

// --------------------------------------------------------------------------
// Helpers
// --------------------------------------------------------------------------

fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn format_mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

fn piece_glyph(piece: Piece) -> &'static str {
    match piece.role {
        Role::King => "\u{265A}",
        Role::Queen => "\u{265B}",
        Role::Rook => "\u{265C}",
        Role::Bishop => "\u{265D}",
        Role::Knight => "\u{265E}",
        Role::Pawn => "\u{265F}",
    }
}

fn square_center(square: Square, origin: Pos2, sq: f32, flipped: bool) -> Pos2 {
    let file = square.file().to_usize();
    let rank = square.rank().to_usize();
    let (col, row) = if flipped {
        (7 - file, rank)
    } else {
        (file, 7 - rank)
    };
    pos2(
        origin.x + (col as f32 + 0.5) * sq,
        origin.y + (row as f32 + 0.5) * sq,
    )
}

fn square_at(pointer: Pos2, origin: Pos2, sq: f32, flipped: bool) -> Option<Square> {
    let x = (pointer.x - origin.x) / sq;
    let y = (pointer.y - origin.y) / sq;
    if !(0.0..8.0).contains(&x) || !(0.0..8.0).contains(&y) {
        return None;
    }
    let col = x.floor() as usize;
    let row = y.floor() as usize;
    let (file, rank) = if flipped {
        (7 - col, row)
    } else {
        (col, 7 - row)
    };
    Some(Square::from_coords(
        File::new(file as u32),
        Rank::new(rank as u32),
    ))
}

fn tint_square(
    painter: &egui::Painter,
    square: Square,
    origin: Pos2,
    sq: f32,
    flipped: bool,
    color: Color32,
) {
    let center = square_center(square, origin, sq, flipped);
    let rect = Rect::from_center_size(center, Vec2::splat(sq));
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110);
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, color), StrokeKind::Inside);
}

fn draw_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, sq: f32) {
    let delta = to - from;
    let length = delta.length();
    if length < 1.0 {
        return;
    }
    let direction = delta / length;
    let start = from + direction * (sq * 0.38);
    let end = to - direction * (sq * 0.30);

    let head_length = sq * 0.28;
    let head_width = sq * 0.30;
    let width = (sq * 0.11).clamp(4.0, 8.0);
    let shaft_end = end - direction * (head_length * 0.75);
    painter.line_segment([start, shaft_end], Stroke::new(width, ARROW));

    let perpendicular = Vec2::new(-direction.y, direction.x);
    painter.add(egui::Shape::convex_polygon(
        vec![
            end,
            end - direction * head_length + perpendicular * (head_width * 0.5),
            end - direction * head_length - perpendicular * (head_width * 0.5),
        ],
        ARROW,
        Stroke::NONE,
    ));
}

fn wrap_pv(score: &str, san: &str, width: f32) -> String {
    let max_chars = (((width - 34.0) / 7.8).floor() as usize).clamp(16, 90);
    let prefix = format!("{score:>7}   ");
    let indent = " ".repeat(prefix.chars().count());
    let mut lines = Vec::new();
    let mut current = prefix;
    let mut has_move = false;

    for token in san.split_whitespace() {
        let extra = if has_move { 1 } else { 0 };
        if has_move && current.chars().count() + extra + token.chars().count() > max_chars {
            lines.push(current);
            current = indent.clone();
            has_move = false;
        }
        if has_move {
            current.push(' ');
        }
        current.push_str(token);
        has_move = true;
    }
    lines.push(current);
    lines.join("\n")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn pgn_header_summary(headers: &[(String, String)]) -> String {
    let field = |name: &str| -> Option<&str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty() && *value != "?")
    };
    let white = field("White");
    let black = field("Black");
    let event = field("Event");
    let date = field("Date").filter(|date| *date != "????.??.??");
    let result = field("Result");
    let mut parts = Vec::new();
    if let (Some(white), Some(black)) = (white, black) {
        parts.push(format!("{white} - {black}"));
    } else if let Some(name) = white.or(black) {
        parts.push(name.to_owned());
    }
    if let Some(event) = event {
        parts.push(event.to_owned());
    }
    if let Some(date) = date {
        parts.push(date.to_owned());
    }
    if let Some(result) = result {
        parts.push(result.to_owned());
    }
    parts.join(" · ")
}

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    // System fonts with chess piece glyphs (U+265A..U+265F). These are loaded
    // at runtime rather than bundled so the app keeps a small footprint.
    let candidates = [
        r"C:\Windows\Fonts\seguisym.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSerif.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
    ];
    let bytes = candidates.iter().find_map(|path| std::fs::read(path).ok());

    let mut chain = Vec::new();
    if let Some(bytes) = bytes {
        fonts.font_data.insert(
            "chess_symbols".to_owned(),
            std::sync::Arc::new(FontData::from_owned(bytes)),
        );
        chain.push("chess_symbols".to_owned());
    }
    chain.extend(proportional);
    fonts
        .families
        .insert(FontFamily::Name(PIECE_FONT_FAMILY.into()), chain);
    ctx.set_fonts(fonts);
}

fn configure_style(ctx: &Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = PANEL_DARK;
    visuals.faint_bg_color = Color32::from_rgb(0x2c, 0x2c, 0x36);
    visuals.override_text_color = Some(FG);
    visuals.selection.bg_fill = Color32::from_rgb(0x3a, 0x5a, 0x8a);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2e, 0x2e, 0x38);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2e, 0x2e, 0x38);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x48);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x3a, 0x3a, 0x48);
    visuals.widgets.active.bg_fill = Color32::from_rgb(0x44, 0x44, 0x56);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x44, 0x44, 0x56);
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn board_geometry_round_trips_in_both_orientations() {
        let origin = pos2(30.0, 40.0);
        for flipped in [false, true] {
            for index in 0..64u32 {
                let square = Square::new(index);
                let center = square_center(square, origin, 64.0, flipped);
                let rect = Rect::from_min_size(origin, Vec2::splat(64.0 * 8.0));
                assert_eq!(
                    square_at(center, rect.min, 64.0, flipped),
                    Some(square),
                    "flipped={flipped} square={square}"
                );
            }
        }
        let rect = Rect::from_min_size(origin, Vec2::splat(64.0 * 8.0));
        assert_eq!(
            square_at(origin - Vec2::splat(1.0), origin, 64.0, false),
            None
        );
        assert_eq!(
            square_at(rect.max + Vec2::splat(1.0), origin, 64.0, false),
            None
        );
    }

    #[test]
    fn orientation_places_ranks_correctly() {
        let origin = Pos2::ZERO;
        let e4 = Square::from_ascii(b"e4").unwrap();
        let white_view = square_center(e4, origin, 64.0, false);
        // e-file is column 4, rank 4 is row 4 counted from the top.
        assert!(white_view.x > 4.0 * 64.0 && white_view.x < 5.0 * 64.0);
        assert!(white_view.y > 4.0 * 64.0 && white_view.y < 5.0 * 64.0);
        let black_view = square_center(e4, origin, 64.0, true);
        assert!((black_view.x + white_view.x - 8.0 * 64.0).abs() < 0.01);
        assert!((black_view.y + white_view.y - 8.0 * 64.0).abs() < 0.01);
    }

    #[test]
    fn pv_wrapping_keeps_every_move() {
        let san = "e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7 Re1 b5 Bb3 d6 c3 O-O";
        let wrapped = wrap_pv("+0.31", san, 300.0);
        let joined = wrapped.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(joined, format!("+0.31 {san}"));
        assert!(wrapped.starts_with("  +0.31   e4"));
        assert!(wrapped.lines().count() > 1);
        assert!(wrapped.lines().nth(1).unwrap().starts_with("          "));
        // Long lines do not exceed the character budget by much.
        assert!(wrapped.lines().all(|line| line.chars().count() <= 34));
    }

    #[test]
    fn piece_glyphs_cover_all_pieces() {
        for role in [
            Role::King,
            Role::Queen,
            Role::Rook,
            Role::Bishop,
            Role::Knight,
            Role::Pawn,
        ] {
            let glyph = piece_glyph(Piece {
                color: Color::White,
                role,
            });
            assert_eq!(glyph.chars().count(), 1);
            assert!(glyph.chars().next().unwrap() >= '\u{265A}');
        }
    }

    #[test]
    fn megabytes_are_formatted() {
        assert_eq!(format_mb(0), "0.0");
        assert_eq!(format_mb(1024 * 1024), "1.0");
        assert_eq!(format_mb(81_500_000), "77.7");
    }

    #[test]
    fn lichess_url_is_oriented_and_escaped() {
        assert_eq!(
            lichess_analysis_url(START_FEN, true),
            "https://lichess.org/analysis/rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR_w_KQkq_-_0_1?color=white"
        );
        let black = "8/8/8/8/8/8/8/K6k b - - 3 42";
        assert!(lichess_analysis_url(black, false).ends_with("?color=black"));
    }

    #[test]
    fn themes_and_option_defaults_are_looked_up() {
        assert_eq!(board_palette("green").key, "green");
        assert_eq!(board_palette("unknown").key, board_palette("brown").key);
        assert_eq!(piece_palette("ivory").key, "ivory");
        assert_eq!(piece_palette("").key, "classic");
        let spin = UciOption {
            name: "Skill Level".to_owned(),
            kind: "spin".to_owned(),
            default: Some("20".to_owned()),
            min: Some(0),
            max: Some(100),
            vars: Vec::new(),
        };
        assert_eq!(default_option_value(&spin), "20");
        let check = UciOption {
            name: "UCI_Chess960".to_owned(),
            kind: "check".to_owned(),
            default: None,
            min: None,
            max: None,
            vars: Vec::new(),
        };
        assert_eq!(default_option_value(&check), "false");
    }

    #[test]
    fn header_summary_skips_unknown_fields() {
        let headers = vec![
            ("White".to_owned(), "Alice".to_owned()),
            ("Black".to_owned(), "Bob".to_owned()),
            ("Event".to_owned(), "?".to_owned()),
            ("Date".to_owned(), "2026.12.16".to_owned()),
            ("Result".to_owned(), "1-0".to_owned()),
        ];
        assert_eq!(
            pgn_header_summary(&headers),
            "Alice - Bob · 2026.12.16 · 1-0"
        );
        assert_eq!(pgn_header_summary(&[]), "");
    }
}
