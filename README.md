# Chess Position Analyzer

[![CI](https://github.com/VV-Servicess/chess-position-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/VV-Servicess/chess-position-analyzer/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)
[![Rust 1.97+](https://img.shields.io/badge/rust-1.97%2B-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)

A fast, native desktop board for studying chess positions with
[Stockfish](https://stockfishchess.org/). Paste a FEN, click through moves, and
watch the engine's best move, evaluation and top three lines update live.

Version 2.0 is a rewrite in **Rust** with an `egui` interface. It ships as one
small executable, lets you **pick or change the engine right inside the app**,
and **installs Stockfish automatically on first launch** if none is found.

![Screenshot of Chess Position Analyzer](docs/screenshot.png)

## Features

- **Paste a position** — a plain FEN, a FEN surrounded by other text, or a
  Lichess analysis URL. The FEN is extracted automatically.
- **Choose your engine in-app** — the **Engine** dropdown lists every UCI
  engine found on the machine. Use **Browse…** to add any other UCI engine
  executable, or **Rescan** after installing one. Your choice is remembered
  between sessions.
- **Automatic setup** — if no engine is installed, the app downloads the
  latest official Stockfish release for your platform from GitHub, unpacks it
  into its own data folder and starts analysing. Progress is shown in the
  window; there is also an **Install Stockfish** / **Retry download** button.
  No Python, no package manager and no manual setup are required.
- **Click-to-move board** — select a piece, legal moves are dotted, click a
  square to play it. Promotions default to a queen, undo and board flip are
  one key/button away.
- **Live Stockfish analysis** — the best move is drawn as an arrow, with an
  evaluation bar, an evaluation from White's point of view, and the top three
  principal variations in SAN with depth, node count and speed.
- **Configurable thinking time** — 1, 2, 3, 5 or 10 seconds per position,
  or a fixed depth of 18, 22 or 26. Settings persist in a small config file.
- **Study tool, not a playing aid** — see [Fair play](#fair-play).

## Requirements

- A desktop OS with OpenGL: Windows 10/11, Linux (X11 or Wayland) or macOS.
- For the automatic engine install: an internet connection on first launch.
- Optional: an existing Stockfish (or any UCI engine) installation, or a Rust
  toolchain if you want to build from source.

## Quick start

Grab the latest release from the
[releases page](https://github.com/VV-Servicess/chess-position-analyzer/releases):

- **Windows**: download `chess-position-analyzer.exe` and run it — or clone the
  repository and double-click `run.bat` (it builds the release binary on first
  run if Cargo is available).
- **Linux / macOS**: download the archive for your platform, unpack it and run
  `./chess-position-analyzer`.

On the first start the app looks for Stockfish. If it cannot find one it
downloads the official build into its application-data folder automatically
(about 40–80 MB, shown in the status bar). After that, everything works offline.

### Build from source

```bash
git clone https://github.com/VV-Servicess/chess-position-analyzer.git
cd chess-position-analyzer
cargo build --release
./target/release/chess-position-analyzer
```

On Debian/Ubuntu the build needs the usual windowing/OpenGL headers:

```bash
sudo apt-get install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libx11-dev libxcursor-dev libxi-dev libxrandr-dev libgl1-mesa-dev libegl1-mesa-dev
```

## Using it

1. Copy a FEN (or a Lichess analysis link) and press **Ctrl+V**, or paste it
   into the FEN box at the bottom and press **Enter**.
2. Click a piece and then a target square to explore moves.
3. Use the **think for** dropdown to trade speed for accuracy.
4. Pick a different engine from the **Engine** dropdown at the top; the
   position is analysed again immediately.

| Shortcut | Action |
| --- | --- |
| `Ctrl+V` | Paste a FEN from the clipboard |
| `Enter` (in the FEN box) | Load the typed FEN |
| `F` | Flip the board |
| `Backspace` | Undo the last move |
| `Esc` | Clear the current selection |

Open directly on a position:

```bash
chess-position-analyzer --fen "rnbqkb1r/1p2pppp/p2p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6"
chess-position-analyzer "https://lichess.org/analysis/standard/r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R_b_KQkq_-_3_3"
```

## Finding and changing the engine

The app looks for an engine in this order:

1. `--engine PATH` (or a path you picked previously in the app)
2. the `STOCKFISH_PATH` environment variable
3. common installation folders (e.g. `%LOCALAPPDATA%\Programs\Stockfish`,
   `%LOCALAPPDATA%\Programs\Stockfish\Stockfish 18`, `/usr/bin/stockfish`,
   `/usr/local/bin/stockfish`, Homebrew paths)
4. engines installed by the app itself under
   `%LOCALAPPDATA%\chess-position-analyzer\engine` (Linux:
   `~/.local/share/chess-position-analyzer/engine`, macOS:
   `~/Library/Application Support/chess-position-analyzer/engine`)
5. `stockfish` on your `PATH`

Every engine discovered this way appears in the **Engine** dropdown. If none is
found, the app downloads the latest official Stockfish release automatically.
**Browse…** accepts any UCI-compatible engine binary, and **Rescan** refreshes
the list after you have installed something new.

The selection, thinking time, thread count, hash size and board orientation are
saved to:

- Windows: `%APPDATA%\ChessPositionAnalyzer\config.json`
- Linux: `~/.config/ChessPositionAnalyzer/config.json`
- macOS: `~/Library/Application Support/ChessPositionAnalyzer/config.json`

## Options

```text
Analyse chess positions with Stockfish in a desktop window.

Usage:
  chess-position-analyzer [OPTIONS] [FEN]

Arguments:
  [FEN]              FEN string (or a Lichess analysis URL) to open with

Options:
  --fen <FEN>        same as the positional argument, for convenience
  --engine <PATH>    path to a UCI engine executable (or set STOCKFISH_PATH;
                     otherwise auto-detected, and downloaded if missing)
  --threads <N>      Stockfish threads (default: saved setting, initially 6)
  --hash <MB>        Stockfish hash size in MB (default: saved setting, initially 1024)
  --flip             show the board from Black's side
  -h, --help         print this help and exit
  -V, --version      print the version and exit
```

## How it works

- `src/app.rs` — the `egui`/`eframe` desktop interface: board painting,
  click-to-move interaction, engine picker, automatic-install progress and the
  evaluation panel.
- `src/engine.rs` — a background engine thread that owns the UCI process and
  asks for three lines (`MultiPV=3`) with a `go`/`stop` stream, so a new
  position interrupts the old search instead of queueing.
- `src/position.rs` / `src/fen.rs` — chess rules, FEN/URL parsing, legal moves
  and SAN variations via [shakmaty](https://github.com/niklasf/shakmaty).
- `src/discovery.rs` — finds installed engines and builds the picker list.
- `src/bootstrap.rs` — downloads, verifies, extracts and installs the latest
  Stockfish release when no engine is available.
- `src/config.rs`, `src/score.rs`, `src/uci.rs` — persistent settings, score
  formatting and UCI output parsing.

## Development

```bash
cargo test --all-targets     # unit + engine integration tests (engine tests skip if Stockfish is absent)
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

The end-to-end installer check is ignored by default because it downloads
Stockfish from GitHub and writes to the app's data folder:

```bash
cargo test --test engine_integration -- --ignored --nocapture
```

CI runs the Rust test suite, Clippy, rustfmt and a release build on Ubuntu and
Windows, plus the legacy Python test suite.

### Legacy Python version

The original 1.0 tkinter app still lives in [`python/`](python/README.md) and
can be run with `python -m pip install -r python/requirements.txt` followed by
`python python/position_analyzer.py`. It is kept for reference only; new work
goes into the Rust app.

## Fair play

This is an **analysis and study tool**. Using it to get engine moves during a
live game against another person is cheating and violates the rules of every
major online chess site. It has no live-game integration, no overlay and no
second-screen assistance mode, and none will be added. Analyse your finished
games instead — that is where the improvement actually comes from.

## License

[GPL-3.0-or-later](LICENSE). The app links against
[shakmaty](https://github.com/niklasf/shakmaty), which is licensed under the
GPL, so this project uses the same license.

Stockfish itself is a separate program invoked over UCI. When you ask the app
to install it, it downloads the unmodified official release from the Stockfish
project; Stockfish is distributed under the GPL by the Stockfish project.
