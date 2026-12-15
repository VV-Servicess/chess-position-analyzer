//! The egui desktop interface.
//!
//! Left: click-to-move board, FEN box and action buttons. Right: evaluation
//! bar, evaluation score and the top three Stockfish lines. Top: engine picker
//! (with Browse / Rescan / Install). Bottom: status and thinking-time picker.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use eframe::egui::{
    self, pos2, Align, Align2, Color32, ComboBox, Context, CursorIcon, FontData, FontDefinitions,
    FontFamily, FontId, Key, Label, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, TextEdit, TextStyle, Ui, Vec2,
};
use shakmaty::{Color, File, Piece, Rank, Role, Square};

use crate::bootstrap::{spawn_install, BootstrapEvent};
use crate::config::Config;
use crate::discovery::{discover_engines, engine_label, resolve_executable, DiscoveredEngine};
use crate::engine::{EngineEvent, EngineHandle, ThinkLimit, LIMIT_CHOICES, MULTIPV};
use crate::fen::parse_fen;
use crate::position::{position_from_fen, variation_san, GameState, PV_PLIES, START_FEN};
use crate::score::Score;
use crate::uci::InfoUpdate;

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

const LIGHT_SQ: Color32 = Color32::from_rgb(0xf0, 0xd9, 0xb5);
const DARK_SQ: Color32 = Color32::from_rgb(0xb5, 0x88, 0x63);
const HILIGHT: Color32 = Color32::from_rgb(0xf7, 0xf7, 0x69);
const SEL_RING: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xff);
const ARROW: Color32 = Color32::from_rgb(0x3f, 0x7f, 0xd4);

const BOARD_MARGIN: f32 = 20.0;

const PIECE_FONT_FAMILY: &str = "chess";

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
}

#[derive(Debug, Clone)]
struct LineData {
    score: Score,
    san: String,
}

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

    gen: u64,
    lines: [Option<LineData>; 3],
    best_move: Option<(Square, Square)>,
    thinking: bool,
    depth: Option<u32>,
    nodes: Option<u64>,
    nps: Option<u64>,

    limit_choice: String,
    threads: u32,
    hash_mb: u32,
    config: Config,

    bootstrap_rx: Option<Receiver<BootstrapEvent>>,
    bootstrap_stage: String,
    bootstrap_progress: Option<(u64, Option<u64>)>,
    bootstrap_failed: Option<String>,
}

impl AnalyzerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: StartupOptions) -> Self {
        install_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);

        let mut config = Config::load_default();
        if let Some(threads) = options.threads {
            config.threads = threads;
        }
        if let Some(hash_mb) = options.hash_mb {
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
            crate::engine::DEFAULT_LIMIT_CHOICE.to_owned()
        };
        config.limit_choice = limit_choice.clone();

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
            gen: 0,
            lines: [None, None, None],
            best_move: None,
            thinking: false,
            depth: None,
            nodes: None,
            nps: None,
            limit_choice,
            threads: config.threads,
            hash_mb: config.hash_mb,
            config,
            bootstrap_rx: None,
            bootstrap_stage: String::new(),
            bootstrap_progress: None,
            bootstrap_failed: None,
        };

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

    fn start_engine(&mut self, path: &Path) -> bool {
        self.stop_engine();
        self.engine_name = None;
        self.selected_engine = Some(path.to_path_buf());
        let path_string = path.to_string_lossy().into_owned();
        match EngineHandle::spawn(path, self.threads, self.hash_mb, MULTIPV) {
            Ok((handle, events)) => {
                self.engine = Some(handle);
                self.engine_events = Some(events);
                self.config.engine_path = Some(path_string);
                self.save_config();
                self.request_analysis();
                true
            }
            Err(message) => {
                self.engine = None;
                self.engine_events = None;
                self.thinking = false;
                self.lines = [None, None, None];
                self.best_move = None;
                self.status = message;
                self.status_is_error = true;
                // Do not keep a broken engine saved, so the next launch can
                // fall back to another installed engine.
                if self.config.engine_path.as_deref() == Some(path_string.as_str()) {
                    self.config.engine_path = None;
                    self.save_config();
                }
                false
            }
        }
    }

    fn stop_engine(&mut self) {
        self.engine_events = None;
        if let Some(mut handle) = self.engine.take() {
            handle.shutdown();
        }
        self.thinking = false;
    }

    /// Switch to the engine at `path`, remember it, and start analysing.
    fn switch_engine(&mut self, path: PathBuf) {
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
        self.lines = [None, None, None];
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
            if self.bootstrap_rx.is_none() && self.bootstrap_failed.is_none() {
                self.status = "Stockfish not found - click Install Stockfish, use Browse..., or set STOCKFISH_PATH."
                    .to_owned();
                self.status_is_error = true;
            }
            return;
        };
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
                EngineEvent::Info { gen, info } => {
                    if gen == self.gen {
                        self.apply_info(&info);
                    }
                }
                EngineEvent::SearchFinished { gen } => {
                    if gen == self.gen {
                        self.thinking = false;
                    }
                }
                EngineEvent::Exited { message, .. } => {
                    self.thinking = false;
                    self.status = format!(
                        "Engine stopped ({message}). Pick another engine, rescan, or restart the app."
                    );
                    self.status_is_error = true;
                    self.engine_events = None;
                    self.engine = None;
                }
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
        self.lines[index] = Some(LineData { score, san });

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

    // -- board actions ---------------------------------------------------

    fn apply_fen_from_entry(&mut self) {
        let outcome = parse_fen(&self.fen_text).and_then(|fen| {
            let pos = position_from_fen(&fen)?;
            Ok((fen, pos))
        });
        match outcome {
            Ok((fen, pos)) => {
                self.state.set_position(pos);
                self.fen_text = fen;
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

    fn undo(&mut self) {
        if self.state.undo() {
            self.fen_text = self.state.fen();
            self.request_analysis();
        }
    }

    fn reset_board(&mut self) {
        let pos = position_from_fen(START_FEN).expect("valid start FEN");
        self.state.set_position(pos);
        self.fen_text = self.state.fen();
        self.request_analysis();
    }

    fn save_config(&mut self) {
        self.config.limit_choice = self.limit_choice.clone();
        self.config.threads = self.threads;
        self.config.hash_mb = self.hash_mb;
        self.config.flipped = self.state.flipped;
        let _ = self.config.save_default();
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        let wants_keyboard = ctx.egui_wants_keyboard_input();
        let (escape, flip, undo, paste) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::F),
                i.key_pressed(Key::Backspace),
                i.modifiers.command && i.key_pressed(Key::V),
            )
        });
        if escape {
            self.state.clear_selection();
        }
        if !wants_keyboard {
            if flip {
                self.flip_board();
            }
            if undo && !paste {
                self.undo();
            }
            if paste {
                self.paste_fen();
            }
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
                    .width(300.0)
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
                        .on_hover_text("Download the latest official Stockfish release")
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
                ui.label(
                    RichText::new(format!(
                        "{} threads · {} MB hash",
                        self.threads, self.hash_mb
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
                        self.fen_text = self.state.fen();
                        self.request_analysis();
                    }
                }
            }
        }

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
                painter.rect_filled(square_rect, 0.0, if dark { DARK_SQ } else { LIGHT_SQ });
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
            if piece.color == Color::White {
                painter.text(
                    center + Vec2::new(1.0, 2.0),
                    Align2::CENTER_CENTER,
                    glyph,
                    piece_font.clone(),
                    Color32::from_rgb(0x5b, 0x53, 0x48),
                );
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    glyph,
                    piece_font.clone(),
                    Color32::from_rgb(0xfb, 0xfb, 0xfb),
                );
            } else {
                painter.text(
                    center + Vec2::new(1.0, 2.0),
                    Align2::CENTER_CENTER,
                    glyph,
                    piece_font.clone(),
                    Color32::from_rgb(0x0e, 0x0e, 0x0e),
                );
                painter.text(
                    center,
                    Align2::CENTER_CENTER,
                    glyph,
                    piece_font.clone(),
                    Color32::from_rgb(0x1b, 0x1b, 0x1b),
                );
            }
        }

        // Best-move arrow.
        if let Some((from, to)) = self.best_move {
            let start = square_center(from, origin, sq, flipped);
            let end = square_center(to, origin, sq, flipped);
            draw_arrow(&painter, start, end, sq);
        }
    }

    // -- drawing: evaluation panel ---------------------------------------

    fn draw_eval_panel(&mut self, ui: &mut Ui, panel_height: f32) {
        let white_to_move = self.state.white_to_move();
        let game_over = self.state.is_game_over();
        let top_score = self.lines[0].as_ref().map(|line| line.score);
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
        ui.add_space(8.0);

        let body_height = (panel_height - 42.0).max(160.0);
        ui.horizontal_top(|ui| {
            // Evaluation bar.
            let (bar_rect, _) =
                ui.allocate_exact_size(Vec2::new(26.0, body_height), Sense::hover());
            let painter = ui.painter_at(bar_rect);
            painter.rect_filled(bar_rect, 2.0, Color32::from_rgb(0x10, 0x10, 0x14));
            let inner = bar_rect.shrink(2.0);
            let share = top_score
                .map(|score| score.white_share(white_to_move))
                .unwrap_or(0.5)
                .clamp(0.02, 0.98);
            let white_height = inner.height() * share;
            let white_rect =
                Rect::from_min_max(pos2(inner.min.x, inner.max.y - white_height), inner.max);
            painter.rect_filled(white_rect, 1.0, Color32::from_rgb(0xf2, 0xf2, 0xf2));
            painter.line_segment(
                [
                    pos2(bar_rect.min.x, white_rect.min.y),
                    pos2(bar_rect.max.x, white_rect.min.y),
                ],
                Stroke::new(2.0, ACCENT),
            );

            ui.add_space(10.0);
            ui.vertical(|ui| {
                let available_width = ui.available_width().max(180.0);
                for (i, line) in self.lines.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}.", i + 1)).color(DIM).monospace());
                        match line {
                            Some(line) => {
                                let score = line.score.format_white(white_to_move);
                                let text = wrap_pv(&score, &line.san, available_width);
                                ui.add(
                                    Label::new(RichText::new(text).color(FG).monospace())
                                        .selectable(true),
                                );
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
                    ui.add_space(10.0);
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
                        "{name}  ·  {} threads  ·  {} MB hash",
                        self.threads, self.hash_mb
                    ))
                    .color(DIM)
                    .size(11.5),
                );
                ui.label(
                    RichText::new("click a piece, then a square, to explore")
                        .color(DIM)
                        .size(11.5),
                );
            });
        });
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
                let square = ((available.y - 122.0) / 8.0).floor().clamp(40.0, 68.0);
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
                                    .on_hover_text("Shortcut: Backspace")
                                    .clicked()
                                {
                                    self.undo();
                                }
                                if ui.button("New game").clicked() {
                                    self.reset_board();
                                }
                            });
                        },
                    );

                    ui.add_space(12.0);

                    let right_width = (available.x - board_px - 12.0).max(240.0);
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
        self.handle_shortcuts(&ctx);
        self.draw_ui(ui);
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
}
