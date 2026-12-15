# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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

[2.0.0]: https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/v2.0.0
[1.0.0]: https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/v1.0.0
