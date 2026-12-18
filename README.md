# Chess Position Analyzer

[![CI](https://github.com/VV-Servicess/chess-position-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/VV-Servicess/chess-position-analyzer/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)
[![Rust 1.97+](https://img.shields.io/badge/rust-1.97%2B-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)

A fast, native desktop board for studying chess positions with
[Stockfish](https://stockfishchess.org/). Paste a FEN or a Lichess analysis
link, import a PGN, click through moves, and watch the engine's best moves,
evaluation and principal variations update live.

Version 2.2 is a native **Rust** app with an `egui` interface. It ships as one
small executable, lets you **pick or change the engine right inside the app**,
**installs Stockfish automatically on first launch** if none is found (with
SHA-256 verification), and adds a variation tree with annotated PGN
variations, a move-quality report with exportable Markdown/HTML reports, a
board editor, opening names and a Lichess explorer, recents/bookmarks/session
resume, per-position analysis caching, custom and infinite analysis with
**Stop**, verified update checks, diagnostics and optional portable mode.

![Screenshot of Chess Position Analyzer](docs/screenshot.png)

## Features

- **Paste a position** — a plain FEN, a FEN surrounded by other text, or a
  Lichess analysis URL. The FEN is extracted automatically.
- **PGN import and navigation** — open a `.pgn` file, paste PGN text from the
  clipboard, or start with `--pgn FILE`. Multi-game PGNs get a game picker.
  Step through the game with the move-list buttons, click any move to jump to
  it, or use the keyboard/arrow shortcuts. **Save PGN…** exports the whole
  game including variations, comments and NAGs; **Copy line PGN** copies the
  current line.
- **Variation tree** — branch from any move by playing a different
  continuation. Switch between sibling variations with the move-list controls
  or `Up`/`Down`, follow continuations from the shown position, **Promote to
  mainline**, **Delete branch**, and annotate moves with comments and NAGs
  (`!`, `?`, `!!`, `??`, `!?`, `?!`). Nested annotated-PGN variations round-trip
  through import and export.
- **Move-quality report** — once the evaluation graph is computed, moves are
  classified as inaccuracies, mistakes or blunders and highlighted in the move
  list and graph, with "best move was…" suggestions, ACPL/accuracy per side and
  **Jump to biggest swing**.
- **Exportable analysis report** — save a Markdown or self-contained HTML
  report with PGN headers, the evaluation graph (inline SVG in HTML), key
  moments, engine lines, saved notes and the mistake summary.
- **Recents, bookmarks and resume** — recently opened PGN files and labelled
  bookmarked positions are listed in the sidebar; the last session can be
  resumed at startup.
- **Board editor** — place or remove pieces, set side to move, castling
  rights, en passant square and move counters, preview/copy the FEN and apply
  the edited position to the board.
- **Opening names and explorer** — local ECO opening names are shown for the
  current line; the optional Lichess opening explorer shows game statistics and
  clickable moves with disk caching and online/offline state.
- **Engine polish** — per-FEN analysis cache restored while navigating with a
  cached/refreshing indicator, custom time/depth limits, **Infinite** analysis
  with a **Stop** button, cancellable graph evaluation, adjustable graph depth
  (`2`–`30`, default `12`), and distinct Syzygy tablebase-hit display.
- **Move list and timeline** — undo, redo, jump to the start/end, and see move
  numbers generated correctly for normal games, black-to-move starts and FEN
  setup positions.
- **Click-to-move board** — select a piece, legal moves are dotted, click a
  square to play it. Castling targets the king's destination, promotions
  default to a queen, and undo/flip are one key or button away.
- **Keyboard move entry** — type moves straight onto the board (or into the
  Move box): UCI coordinate moves like `e2e4`/`e7e8q` or SAN like `Nf3`,
  `exd5`, `O-O` and `e8=Q#`. Press `Enter` to play. Multiple space-separated
  moves can be entered at once.
- **Live Stockfish analysis** — the engine's best move is drawn as an arrow,
  with an evaluation bar, an evaluation from White's point of view, and
  principal variations in SAN with depth, node count and speed. Show 1–5 lines
  with **MultiPV** (default 3) and **click a line to play its first move**.
- **Whole-game evaluation graph** — **Evaluate game** scores every position
  of the current game at the configured depth (default 12) on a short-lived,
  separate engine process so interactive analysis is untouched. Progress is
  shown while it runs; evaluation can be cancelled and partial results stay
  visible; click anywhere on the plotted graph to jump to that move.
- **Analysis cache** — engine results are cached per FEN in memory for the
  session. Navigating back to a position restores its lines immediately with a
  cached/refreshing indicator while the live engine refreshes them.
- **Analysis notes** — each position has a notes box. Notes are saved per
  canonical FEN and restored when you return to that position, even across
  sessions.
- **In-app Settings dialog** — configure threads, hash size, MultiPV, a Syzygy
  tablebase folder (`SyzygyPath`), engine-specific UCI options (including
  button options such as **Clear Hash**), and board/piece themes. **Apply**
  saves the settings and sends live option changes to the running engine
  before re-analysing.
- **Choose your engine in-app** — the **Engine** dropdown lists every UCI
  engine found on the machine. Use **Browse…** to add any other UCI engine
  executable, or **Rescan** after installing one. Your choice is remembered
  between sessions.
- **Automatic, verified setup** — if no engine is installed, the app downloads
  the latest official Stockfish release for your platform from GitHub, checks
  its SHA-256 against the digest published by the GitHub release API, unpacks
  it into its own data folder and starts analysing. A missing digest or
  mismatched checksum aborts the install with a clear error. Progress is shown
  in the window; there is also an **Install Stockfish** / **Retry download**
  button.
- **Crash recovery** — if the engine process exits unexpectedly, the app
  restarts it with a short backoff and resumes analysis. After three
  consecutive failures without a completed search it stops retrying and asks
  you to pick another engine, rescan, or restart.
- **Themes** — five board palettes (Brown, Green, Blue, Gray, Walnut) and four
  piece styles (Classic, Ivory, Slate, Neon).
- **Open on Lichess** — send the position currently on the board to the
  Lichess analysis board in your browser.
- **Configurable thinking time** — 1, 2, 3, 5 or 10 seconds per position, a
  fixed depth of 18, 22 or 26, any custom time/depth such as `4.5 s` or
  `Depth 24`, or **Infinite** with a **Stop** button. Settings persist in a
  small config file.
- **Updates, diagnostics and configuration exchange** — check GitHub releases
  for a newer version (semver comparison, platform asset selection), download
  the release asset to the app's `updates` folder with SHA-256 verification,
  export a diagnostics report (version, paths, engine state and rotating log),
  and import/export the configuration as JSON.
- **Portable mode** — run with `--portable`, `CPA_PORTABLE=1`, or a
  `portable.flag`/`portable.txt` file next to the executable to keep config,
  logs, caches and updates in a folder beside the executable.
- **Interface polish** — configurable keyboard shortcuts, UI scale
  (`70`–`160%`), high-contrast mode and a show-coordinates toggle.
- **Study tool, not a playing aid** — see [Fair play](#fair-play).

## Requirements

- A desktop OS with OpenGL: Windows 10/11, Linux (X11 or Wayland) or macOS.
- For the automatic engine install: an internet connection on first launch.
- Optional: an existing Stockfish (or any UCI engine) installation, or a Rust
  toolchain if you want to build from source.

## Quick start

Grab the latest release from the
[releases page](https://github.com/VV-Servicess/chess-position-analyzer/releases).
Every release also includes `SHA256SUMS.txt` for verifying downloads.

- **Windows**: download `chess-position-analyzer.exe` and run it, or unpack the
  versioned Windows `.zip`. You can also clone the repository and double-click
  `run.bat` (it builds the release binary on first run if Cargo is available).
- **Linux (x86_64)**: unpack
  `chess-position-analyzer-<version>-linux-x86_64.tar.gz`, then either run
  `./chess-position-analyzer` directly or run `./install.sh` to install the
  binary, `.desktop` entry and icon under `~/.local` for your user.
- **macOS (Apple Silicon and Intel)**: unpack
  `chess-position-analyzer-<version>-macos-universal.zip` and open
  `Chess Position Analyzer.app`. The app is ad-hoc signed but not notarised:
  on first launch, right-click the app and choose **Open** (or allow it under
  **System Settings → Privacy & Security**). If macOS reports that a
  downloaded copy is damaged, clear the quarantine flag:
  `xattr -dr com.apple.quarantine "Chess Position Analyzer.app"`.

On the first start the app looks for Stockfish. If it cannot find one it
downloads the official build into its application-data folder automatically
(about 40–80 MB, shown in the status bar) and verifies its SHA-256 digest.
After that, everything works offline.

Verify release downloads (from the folder containing the downloaded files):

```bash
sha256sum -c SHA256SUMS.txt          # Linux
shasum -a 256 -c SHA256SUMS.txt      # macOS
```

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

The Windows executable gets its embedded icon via `build.rs`; the runtime
window icon is decoded from `assets/icon.png`.

## Using it

1. Copy a FEN (or a Lichess analysis link) and press **Ctrl+V**, or paste it
   into the FEN box at the bottom of the board and press **Enter**.
2. Click a piece and then a target square to explore moves, or type a move
   (`e2e4`, `Nf3`, …) and press **Enter**.
3. Open a PGN with **Open PGN…**, **Paste PGN**, or `--pgn FILE`. Pick another
   game from the **PGN** dropdown when the file contains several games, click
   moves in the move list, or use the `|<` `<` `>` `>|` buttons.
4. Use the **think for** dropdown at the bottom right to trade speed for
   accuracy (including **Infinite**, with a **Stop** button in the evaluation
   panel), and **Settings** at the top right to change threads, hash size,
   MultiPV, Syzygy tablebases, engine options, themes, graph depth, UI scale,
   shortcuts and more.
5. Click a principal variation line to play its first move. Click **Evaluate
   game** to plot the whole game's evaluation; click the graph to jump to a
   move. Type notes in **Analysis notes** to save ideas for the current
   position.
6. Explore variations: play a different move at any point, switch sibling
   variations with the move-list controls or `Up`/`Down`, use **Promote to
   mainline** or **Delete branch**, and annotate moves with comments and NAGs.
   The **Move report** lists mistakes and can **Export Markdown** or **Export
   HTML**; the explorer and opening label sit below the graph.
7. Open **Board editor** to build a position, or **Updates & diagnostics** to
   check for a verified update, export diagnostics, or import/export the
   configuration.

### Keyboard and shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+V` | Paste a FEN or Lichess analysis URL from the clipboard (when no text box is focused) |
| `Enter` | Load the FEN box / play the typed move / play moves typed on the board |
| `F` | Flip the board (when the move box is empty) |
| `Backspace` | Delete the last typed move character, or undo the last move when the move box is empty |
| `Esc` | Clear the typed move, or clear the current selection |
| `Left` / `Right` | Go back / forward one move in the timeline |
| `Home` / `End` | Jump to the start / end of the game |
| `Up` / `Down` | Previous / next sibling variation at the current move |
| `N`, `B`, `R`, `Q`, `K`, `O` (Shift+letter) or `a`–`h` (except `f`) | Start typing a move directly on the board |

These single-key bindings are configurable in **Settings → Shortcuts** (key
names such as `F`, `Backspace`, `Left`, `Home`, `Down` or `Ctrl+Z`; separate
alternatives with commas).

Move input accepts UCI coordinates (`e2e4`, `e7e8q`) or SAN (`Nf3`, `exd5`,
`O-O`, `e8=Q#`); lowercase `f` is reserved for flipping the board, so start
piece moves with the uppercase piece letter or use UCI notation. Spaces
separate several moves to play in sequence, e.g. `1. e4 e5 2. Nf3` can be
typed as `e4 e5 Nf3`.

Open directly on a position or a PGN:

```bash
chess-position-analyzer --fen "rnbqkb1r/1p2pppp/p2p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6"
chess-position-analyzer "https://lichess.org/analysis/standard/r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R_b_KQkq_-_3_3"
chess-position-analyzer --pgn study.pgn
```

## Settings and configuration

Open **Settings** in the top bar to edit:

- **Threads** and **Hash (MB)** — engine search resources.
- **MultiPV** — number of principal variations to show (`1`–`5`, default `3`).
- **SyzygyPath** — optional folder containing Syzygy tablebase files; sent to
  the engine as the `SyzygyPath` UCI option.
- **Board theme** and **Piece style** — visual themes.
- **Think limit** — choose a preset, **Infinite**, or type a custom value such
  as `4.5 s` or `Depth 24`.
- **Graph depth** — evaluation depth for the whole-game graph (`2`–`30`,
  default `12`).
- **UI scale (%)**, **High contrast**, **Show board coordinates**, **Resume
  last session on startup** and **Enable Lichess opening explorer**.
- **Shortcuts** — configurable key bindings for flip, undo/redo, start/end
  and variation navigation.
- **Engine options** — all other UCI options reported by the running engine,
  with appropriate controls (check boxes, spin boxes, combo boxes or text
  fields). Button options have a **Press** button and are triggered
  immediately.

**Apply** saves the values to `config.json`, sends live `setoption`
commands to the running engine and re-requests analysis. Theme changes are
visual and apply right away; button options act immediately without needing
Apply. The config file also stores the selected engine, thinking time, board
orientation, analysis notes, graph depth, recents, bookmarks, last session,
explorer preference, UI preferences and shortcuts.

Config file locations:

- Windows: `%APPDATA%\ChessPositionAnalyzer\config.json`
- Linux: `~/.config/ChessPositionAnalyzer/config.json`
- macOS: `~/Library/Application Support/ChessPositionAnalyzer/config.json`

With **portable mode** (`--portable`, `CPA_PORTABLE=1`, or a `portable.flag` /
`portable.txt` file next to the executable), the config, logs, explorer cache
and downloaded updates live under a `ChessPositionAnalyzer` folder beside the
executable instead. The logs rotate automatically; **Updates & diagnostics**
can export a diagnostics report and import/export the config as JSON.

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

### How analysis and the graph run

The interactive engine runs on a background thread. It completes the UCI
handshake (`uci` → options → `isready` → `uciok`/`readyok`) and then applies
the saved `Threads`, `Hash` and `MultiPV` values plus any saved engine options
and `SyzygyPath`. A new position interrupts an active search with `stop` and a
fresh request supersedes older queued work, so the board stays responsive.

The evaluation graph uses a separate, short-lived engine process with
`MultiPV=1` and the configured graph depth (default 12, adjustable `2`–`30`).
It clamps its hash to 16–256 MB to stay lightweight, allows up to 30 seconds
per position, reports progress after every move and can be cancelled while
keeping partial results. The graph is cleared when the game changes.

Analysis results are cached per FEN in memory for the session. Navigating back
to a position restores its lines immediately and shows a cached/refreshing
indicator while the live engine refreshes them. **Infinite** analysis runs
`go infinite` until **Stop** is pressed; custom limits accept `X s` or
`Depth N`.

### How automatic installation is verified

Stockfish release files are resolved through the GitHub releases API so the
app can read each asset's published `digest`. The downloaded archive is
checked with SHA-256 before anything is extracted or installed. If GitHub does
not publish a `sha256:` digest for the asset, or the computed hash differs, the
install is refused, the archive is removed, and the UI shows the reason. You
can then retry or download Stockfish manually and choose it with **Browse…**.

## Command line

```text
Analyse chess positions with Stockfish in a desktop window.

Usage:
  chess-position-analyzer [OPTIONS] [FEN]

Arguments:
  [FEN]              FEN string (or a Lichess analysis URL) to open with

Options:
  --fen <FEN>        same as the positional argument, for convenience
  --pgn <FILE>       open a PGN file and load its first game
  --engine <PATH>    path to a UCI engine executable (or set STOCKFISH_PATH;
                     otherwise auto-detected, and downloaded if missing)
  --threads <N>      Stockfish threads (default: saved setting, initially 6)
  --hash <MB>        Stockfish hash size in MB (default: saved setting, initially 1024)
  --flip             show the board from Black's side
  --portable         store config, logs and caches next to the executable
                     (also enabled by CPA_PORTABLE=1 or a portable.flag file)
  -h, --help         print this help and exit
  -V, --version      print the version and exit
```

## How it works

- `src/app.rs` — the `egui`/`eframe` desktop interface: board painting,
  click-to-move interaction, PGN controls and variation tree, engine picker,
  Settings, Board editor and Updates/diagnostics windows, evaluation graph and
  move report, explorer, notes, recents/bookmarks, themes and automatic-install
  progress.
- `src/engine.rs` — a background engine thread that owns the UCI process,
  completes the handshake, applies options, and streams `MultiPV` lines with
  `go`/`stop`/`go infinite` so a new request interrupts the old search.
  Handles engine restarts and one-shot button commands.
- `src/graph.rs` — background, cancellable whole-game evaluation and
  evaluation-graph helpers.
- `src/report.rs` — move-quality classification, ACPL/accuracy and Markdown/HTML
  report rendering with an inline SVG graph.
- `src/pgn.rs` — custom PGN reader/exporter: headers, comments, NAGs, nested
  variations, multiple games, and FEN/SetUp starting positions.
- `src/position.rs` / `src/fen.rs` — chess rules, FEN/URL parsing, legal
  moves, keyboard move parsing, variation tree, comments/NAGs and SAN
  variations via [shakmaty](https://github.com/niklasf/shakmaty).
- `src/editor.rs` — board-editor model and FEN validation.
- `src/openings.rs` / `src/explorer.rs` — embedded ECO opening names and the
  Lichess opening explorer with disk caching and offline detection.
- `src/update.rs` — GitHub release update check, semver comparison, platform
  asset selection and SHA-256-verified downloads.
- `src/config.rs`, `src/paths.rs`, `src/diagnostics.rs`, `src/score.rs`,
  `src/uci.rs` — persistent settings, portable-mode paths, rotating logs and
  diagnostics, score formatting and UCI option/output parsing.
- `src/discovery.rs` — finds installed engines and builds the picker list.
- `src/bootstrap.rs` — resolves, downloads, SHA-256-verifies, extracts and
  installs the latest Stockfish release when no engine is available.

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

CI runs rustfmt, Clippy, the test suite and a release build on Ubuntu, Windows
and macOS, alongside the legacy Python test suite. Pushing a `v*` tag runs the
[release workflow](.github/workflows/release.yml), which builds and publishes:

- Windows: `chess-position-analyzer.exe` and a versioned `.zip`
- Linux x86_64: `.tar.gz` containing the binary, `.desktop` entry, icon and
  `install.sh`
- macOS universal: `.zip` containing an ad-hoc-signed
  `Chess Position Analyzer.app` (Apple Silicon + Intel)
- `SHA256SUMS.txt` covering all release files

Packaging templates live in `packaging/linux/` and `packaging/macos/`.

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
