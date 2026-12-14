# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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

[1.0.0]: https://github.com/VV-Servicess/chess-position-analyzer/releases/tag/v1.0.0
