# Chess Position Analyzer

[![CI](https://github.com/VV-Servicess/chess-position-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/VV-Servicess/chess-position-analyzer/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)
[![Python 3.10+](https://img.shields.io/badge/python-3.10%2B-3776AB?logo=python&logoColor=white)](https://www.python.org/downloads/)

A small desktop board for studying chess positions with
[Stockfish](https://stockfishchess.org/). Paste a FEN, click through moves, and
watch the engine's best move, evaluation and top lines update live.

![Screenshot of Chess Position Analyzer](docs/screenshot.png)

## Features

- **Paste a position** — a plain FEN, FEN surrounded by other text, or a
  Lichess analysis URL. The FEN is extracted automatically.
- **Click-to-move board** — select a piece, legal moves are dotted, click a
  square to play it. Promotions default to a queen, undo and board flip are
  one key/button away.
- **Live Stockfish analysis** — the best move is drawn as an arrow, with an
  evaluation bar, an evaluation from White's point of view, and the top three
  principal variations in SAN with depth, node count and speed.
- **Configurable thinking time** — 1, 2, 3, 5 or 10 seconds per position,
  or a fixed depth of 18, 22 or 26.
- **No network, no cloud** — pure Python + tkinter, talking UCI to a local
  Stockfish binary.

## Requirements

- Python **3.10+**
- **tkinter** — included with the python.org installers for Windows and macOS.
  On Debian/Ubuntu: `sudo apt install python3-tk`
- **Stockfish** — a recent release from
  [stockfishchess.org/download](https://stockfishchess.org/download/)

## Quick start

```bash
git clone https://github.com/VV-Servicess/chess-position-analyzer.git
cd chess-position-analyzer
python -m pip install -r requirements.txt
python position_analyzer.py
```

On Windows you can also just double-click `run.bat`.

Or install it as a command:

```bash
python -m pip install .
chess-position-analyzer
```

## Using it

1. Copy a FEN (or a Lichess analysis link) and press **Ctrl+V**, or paste it
   into the FEN box at the bottom and press **Enter**.
2. Click a piece and then a target square to explore moves.
3. Use the **think for** dropdown to trade speed for accuracy.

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

## Finding Stockfish

The app looks for an engine in this order:

1. `--engine PATH`
2. the `STOCKFISH_PATH` environment variable
3. common installation folders (e.g. `%LOCALAPPDATA%\Programs\Stockfish`,
   `/usr/bin/stockfish`, `/usr/local/bin/stockfish`, Homebrew paths)
4. `stockfish` on your `PATH`

If none is found you get a dialog with instructions.

## Options

```text
usage: chess-position-analyzer [-h] [--fen FEN] [--engine PATH]
                               [--threads THREADS] [--hash HASH_MB]
                               [--flip] [--version]
                               [FEN]

positional arguments:
  FEN                 FEN string (or a Lichess analysis URL) to open with

options:
  -h, --help          show this help message and exit
  --fen FEN           same as the positional argument, for convenience
  --engine PATH       path to the Stockfish executable (or set
                      STOCKFISH_PATH; otherwise auto-detected)
  --threads THREADS   Stockfish threads (default: 6)
  --hash HASH_MB      Stockfish hash size in MB (default: 1024)
  --flip              show the board from Black's side
  --version           print the version and exit
```

## How it works

- `position_analyzer.py` — the whole app: a tkinter window, a click-to-move
  board canvas, and a worker thread that owns the Stockfish process.
- The worker asks Stockfish for three lines (`MultiPV=3`) with a `go`/`stop`
  stream, so new positions interrupt the old search instead of queueing.
- `python-chess` handles FEN validation, legal moves, SAN rendering and the
  UCI conversation.

## Development

```bash
python -m pip install -r requirements.txt pytest
python -m pytest
```

The suite covers FEN parsing, score formatting and engine discovery, plus GUI
interaction tests. GUI tests skip automatically when tkinter, a display or
Stockfish is unavailable, and the engine test skips when Stockfish is missing.

CI runs on GitHub Actions for Python 3.10 and 3.12 with Stockfish and Xvfb.

## Fair play

This is an **analysis and study tool**. Using it to get engine moves during a
live game against another person is cheating and violates the rules of every
major online chess site. Analyse your finished games instead — that is where
the improvement actually comes from.

## License

[GPL-3.0-or-later](LICENSE). The app links against
[python-chess](https://github.com/niklasf/python-chess), which is licensed
under the GPL, so this project uses the same license.

Stockfish itself is a separate program invoked over UCI and is not bundled
here; it is distributed under the GPL by the Stockfish project.
