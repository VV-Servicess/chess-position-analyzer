# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.1.0] - 2026-12-16

### Added

- PGN import, export and navigation: **Open PGN…**, **Paste PGN**, **Save
  PGN…**, a game picker for multi-game files, a clickable move list and
  `|<` `<` `>` `>|` navigation buttons. The custom parser handles headers,
  comments, NAGs, nested variations (skipped in favour of the mainline),
  multi-game files and FEN/SetUp starts; `--pgn FILE` opens the first game at
  launch.
- In-app **Settings** dialog for threads, hash size, MultiPV (`1`–`5`),
  `SyzygyPath`, board/piece themes, and engine-specific UCI options with
  check/spin/combo/text controls plus one-shot button options such as
  **Clear Hash**. **Apply** persists settings, sends live `setoption`/button
  commands and re-requests analysis.
- Clickable principal variation lines: clicking a line plays its first move.
- Whole-game **Evaluation graph**: evaluates every position at fixed depth 12
  on a fresh, separate engine process (`MultiPV=1`, hash clamped to 16–256 MB,
  30 s per position), shows progress, and jumps to a move when clicked.
- Per-position **Analysis notes**, stored by canonical FEN in the config file
  and saved as you type.
- Keyboard move entry: type UCI (`e2e4`, `e7e8q`) or SAN (`Nf3`, `exd5`,
  `O-O`, `e8=Q#`) moves on the board or in the Move box and press `Enter`.
  Multiple space-separated moves can be played at once. Global shortcuts for
  `Esc`, `F`, `Backspace`, arrows, `Home` and `End`.
- Board themes (Brown, Green, Blue, Gray, Walnut) and piece styles (Classic,
  Ivory, Slate, Neon).
- **Open on Lichess** button for the position on the board.
- App icon: embedded Windows `.exe` resource and runtime window/app icon
  decoded from `assets/icon.png`.
- Automatic Stockfish installation now resolves the asset through the GitHub
  release API and verifies the downloaded archive's SHA-256 against the
  published `digest` before extracting. Missing or mismatched digests abort
  with a clear error.
- Automatic engine restart after an unexpected exit, with backoff and a limit
  of three consecutive failed restarts without a completed search.
- Linux packaging templates (`.desktop` entry, icon and per-user `install.sh`),
  a macOS `.app` bundle template, and a `v*` tag release workflow that
  publishes Windows exe/zip, Linux x86_64 `.tar.gz`, a macOS universal
  (Apple Silicon + Intel) zip, and `SHA256SUMS.txt`.
- macOS is now covered by the Rust CI job.

### Changed

- `config.json` gains `multipv`, `syzygy_path`, `uci_options`, `board_theme`,
  `piece_theme` and `notes`; older or partial config files load with defaults
  for the new fields.
- The engine worker performs a full UCI handshake, applies saved options after
  `Ready`, stops an active search before `setoption`/button commands, and
  handles coalesced command queues.
- The default window is now `1240×840` with a `1040×720` minimum.
- Loading a PGN game, applying a FEN, starting a new game or playing a new
  move clears the evaluation graph; stepping through existing moves with
  undo, redo or PGN navigation preserves it.
- SAN rendering now uses full SAN with check/mate suffixes, and castling is
  shown and clicked by the king's destination (`e1g1`/`e1c1`) rather than the
  rook square.

## [2.0.0] - 2026-12-15

### Added

- Rewrote the desktop app in Rust with an `egui`/`eframe` interface, shipped as
  a single native executable with no Python runtime dependency.
- In-app engine picker: the **Engine** dropdown lists every discovered UCI
  engine, **Browse…** adds any engine executable, **Rescan** refreshes the
  list, and the selected engine is remembered in the config file.
- Automatic Stockfish setup: when no engine is found, the app downloads the
  latest official Stockfish release for the platform from GitHub (with
  progress display), verifies and extracts it into its own data folder, and
  starts analysing. An **Install Stockfish** / **Retry download** button is
  available in the engine bar.
- Persistent settings in `config.json`: engine path, thinking time, threads,
  hash size and board orientation.
- Native file-picker dialog (**Browse…**), and clipboard support for
  **Paste FEN** / **Copy FEN** and `Ctrl+V`.
- Integration tests that drive a real Stockfish process, plus an ignored
  end-to-end test of the automatic installer.
- CI jobs for the Rust app on Ubuntu and Windows (rustfmt, Clippy, tests and
  release build), alongside the legacy Python tests.

### Changed

- Engine discovery order is now: `--engine` / saved engine, `STOCKFISH_PATH`,
  common installation folders (including versioned Stockfish subfolders),
  the app-managed engine folder, then `PATH`.
- `run.bat` builds and launches the Rust release binary instead of the Python
  script.
- The original Python 1.0 application, tests and packaging moved to
  [`python/`](python/README.md) and remain available as the legacy version.

## [1.0.0] - 2026-12-14

### Added

- Desktop analysis board (tkinter) with a click-to-move board, legal-move
  hints, queen promotion, undo and board flip.
- Paste a plain FEN, FEN embedded in text, or a Lichess analysis URL; the
  position is extracted and validated with python-chess.
- Live Stockfish analysis: best-move arrow, evaluation bar, evaluation from
  White's point of view, and the top three principal variations in SAN.
- Thinking time presets (1, 2, 3, 5, 10 seconds) and fixed depths (18, 22, 26).
- Engine discovery via `--engine`, `STOCKFISH_PATH`, common install locations,
  and `PATH`, with a helpful dialog when Stockfish is missing.
- Command line interface: `--fen`, `--engine`, `--threads`, `--hash`, `--flip`,
  `--version`, and a positional FEN/URL argument.
- Packaging with `pyproject.toml` and a `chess-position-analyzer` console
  script; Windows `run.bat` launcher.
- Test suite (FEN parsing, score formatting, engine discovery, GUI interaction,
  engine integration) and GitHub Actions CI for Python 3.10 and 3.12.

[2.1.0]: https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/v2.1.0
[2.0.0]: https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/v2.0.0
[1.0.0]: https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/v1.0.0
