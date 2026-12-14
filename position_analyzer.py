#!/usr/bin/env python3
"""
Chess Position Analyzer
=======================

A small desktop tool for studying chess positions with Stockfish.

How to use it
-------------
* Paste a FEN (Ctrl+V) anywhere into the FEN box and press Enter.
  You can paste a whole line of text or a Lichess analysis URL - the FEN is
  extracted automatically.
* Click a piece and then a target square to try moves on the board.
  Backspace undoes the last move, F flips the board.
* Stockfish continuously shows its best move (arrow on the board) plus the
  three best lines and an evaluation from White's point of view.

This is an analysis/study board. It is not intended for use during live games
against other people.
"""

from __future__ import annotations

import argparse
import math
import os
import queue
import re
import shutil
import sys
import threading
import tkinter as tk
from tkinter import messagebox, ttk

import chess
import chess.engine

__version__ = "1.0.0"

# --------------------------------------------------------------------------
# Look & feel
# --------------------------------------------------------------------------

BG = "#1b1b20"
PANEL = "#24242c"
PANEL_DARK = "#1f1f26"
FG = "#e8e8ee"
DIM = "#9b9baa"
ACCENT = "#5aa9ff"
BAD = "#ff6b6b"
GOOD = "#8ddc8d"

LIGHT_SQ = "#f0d9b5"
DARK_SQ = "#b58863"
HILIGHT = "#f7f769"
SEL_RING = "#5aa9ff"
ARROW = "#3f7fd4"

SQUARE = 64
MARGIN = 22
BOARD_PX = SQUARE * 8 + MARGIN * 2

PIECE_GLYPHS = {
    "K": "\u265A", "Q": "\u265B", "R": "\u265C",
    "B": "\u265D", "N": "\u265E", "P": "\u265F",
}

START_FEN = chess.STARTING_FEN


# --------------------------------------------------------------------------
# Engine discovery
# --------------------------------------------------------------------------

ENGINE_NAMES = (
    "stockfish",
    "stockfish.exe",
    "stockfish-windows-x86-64-avx2.exe",
    "stockfish-windows-x86-64-avx512.exe",
    "stockfish-windows-x86-64-universal.exe",
    "stockfish-windows-x86-64.exe",
)


def find_engine(explicit=None):
    """Locate a Stockfish executable.

    Search order:
      1. ``explicit`` (``--engine``), which may also be a bare command name
      2. the ``STOCKFISH_PATH`` environment variable
      3. common installation directories per platform
      4. whatever ``stockfish`` resolves to on ``PATH``
    """
    if explicit:
        if os.path.isfile(explicit):
            return explicit
        found = shutil.which(explicit)
        if found:
            return found
        raise FileNotFoundError(f"Stockfish executable not found: {explicit}")

    env_path = os.environ.get("STOCKFISH_PATH")
    if env_path:
        if os.path.isfile(env_path):
            return env_path
        found = shutil.which(env_path)
        if found:
            return found

    candidates = []
    local = os.environ.get("LOCALAPPDATA", "")
    if os.name == "nt" and local:
        base = os.path.join(local, "Programs", "Stockfish")
        candidates += [os.path.join(base, name) for name in ENGINE_NAMES]
        candidates += [os.path.join(base, sub, name)
                       for sub in ("Stockfish 19", "Stockfish 18", "Stockfish")
                       for name in ENGINE_NAMES]
        candidates += [os.path.join(os.environ.get("ProgramFiles", ""),
                                    "Stockfish", name)
                       for name in ENGINE_NAMES]

    candidates += [
        "/usr/bin/stockfish",
        "/usr/local/bin/stockfish",
        "/usr/games/stockfish",
        "/opt/homebrew/bin/stockfish",
        "/opt/local/bin/stockfish",
    ]

    for path in candidates:
        if path and os.path.isfile(path):
            return path

    return shutil.which("stockfish")


# --------------------------------------------------------------------------
# FEN helpers
# --------------------------------------------------------------------------

FEN_RE = re.compile(
    r"((?:[rnbqkpRNBQKP1-8]+/){7}[rnbqkpRNBQKP1-8]+)"
    r"(?:\s+([wb])"
    r"(?:\s+(K?Q?k?q?|-)(?:\s+([a-h][1-8]|-)(?:\s+(\d+)\s+(\d+))?)?)?)?"
)


def parse_fen(text):
    """Extract and normalise a FEN from arbitrary pasted text."""
    text = (text or "").strip()
    if not text:
        raise ValueError("Nothing to read.")

    # Lichess analysis URLs look like  /analysis/<fen with underscores>
    if "lichess.org/analysis" in text:
        tail = text.split("/analysis", 1)[1]
        tail = tail.split("?", 1)[0].split("#", 1)[0].strip("/")
        if tail.startswith("standard/"):
            tail = tail[len("standard/"):]
        if tail:
            text = tail.replace("_", " ")

    match = FEN_RE.search(text)
    if not match:
        raise ValueError("No FEN found in that text.")

    placement = match.group(1)
    turn = match.group(2) or "w"
    castling = match.group(3) or "-"
    ep = match.group(4) or "-"
    half = match.group(5) or "0"
    full = match.group(6) or "1"

    fen = f"{placement} {turn} {castling} {ep} {half} {full}"
    board = chess.Board(fen)  # raises ValueError if invalid
    return board.fen()


def format_score(score, white_pov=True):
    """Return a short display string for a chess.engine.Score."""
    if score is None:
        return "..."
    s = score.pov(chess.WHITE) if white_pov else score
    if s.is_mate():
        mate = s.mate()
        return f"#{mate}" if mate > 0 else f"-#{abs(mate)}"
    cp = s.score() or 0
    return f"{cp / 100:+.2f}"


def white_share(score):
    """Map a White-POV score to 0..1 for the evaluation bar."""
    if score is None:
        return 0.5
    s = score.pov(chess.WHITE)
    if s.is_mate():
        return 1.0 if s.mate() > 0 else 0.0
    cp = max(-1500, min(1500, s.score() or 0))
    return 1.0 / (1.0 + math.exp(-cp / 320.0))


# --------------------------------------------------------------------------
# Engine worker thread
# --------------------------------------------------------------------------

class EngineWorker(threading.Thread):
    """Owns the Stockfish process and runs searches on demand."""

    def __init__(self, path, threads, hash_mb, out_queue):
        super().__init__(daemon=True)
        self.path = path
        self.threads = threads
        self.hash_mb = hash_mb
        self.out = out_queue
        self.tasks = queue.Queue()
        self._stop_event = threading.Event()
        self.multipv = 3

    def submit(self, task):
        # Only the newest request matters: drop anything stale.
        while True:
            try:
                self.tasks.get_nowait()
            except queue.Empty:
                break
        self.tasks.put(task)

    def stop(self):
        self._stop_event.set()
        self.submit(None)

    def run(self):
        if not self.path:
            self.out.put(("error", "Stockfish executable not found.", 0))
            return
        try:
            engine = chess.engine.SimpleEngine.popen_uci(self.path)
        except Exception as exc:  # noqa: BLE001
            self.out.put(("fatal", f"Could not start Stockfish:\n{exc}", 0))
            return

        try:
            engine.configure({"Threads": self.threads, "Hash": self.hash_mb})
            while not self._stop_event.is_set():
                task = self.tasks.get()
                if task is None:
                    break
                try:
                    board = chess.Board(task["fen"])
                    limit = task["limit"]
                    gen = task["gen"]
                    with engine.analysis(board, limit, multipv=self.multipv) as analysis:
                        for info in analysis:
                            if self._stop_event.is_set() or not self.tasks.empty():
                                break
                            self.out.put(("info", gen, info))
                        else:
                            self.out.put(("done", gen, None))
                except Exception as exc:  # noqa: BLE001
                    self.out.put(("error", str(exc), task.get("gen", 0)))
        finally:
            try:
                engine.quit()
            except Exception:  # noqa: BLE001
                pass


# --------------------------------------------------------------------------
# Board drawing
# --------------------------------------------------------------------------

class BoardView(tk.Canvas):
    def __init__(self, master, app):
        super().__init__(master, width=BOARD_PX, height=BOARD_PX,
                         bg=PANEL_DARK, highlightthickness=0, cursor="hand2")
        self.app = app
        self.bind("<Button-1>", self._on_click)

    # -- geometry ---------------------------------------------------------
    def _center(self, square):
        file = chess.square_file(square)
        rank = chess.square_rank(square)
        if self.app.flipped:
            col, row = 7 - file, rank
        else:
            col, row = file, 7 - rank
        return (MARGIN + col * SQUARE + SQUARE / 2,
                MARGIN + row * SQUARE + SQUARE / 2)

    def _square_at(self, x, y):
        col = int((x - MARGIN) // SQUARE)
        row = int((y - MARGIN) // SQUARE)
        if not (0 <= col < 8 and 0 <= row < 8):
            return None
        if self.app.flipped:
            file, rank = 7 - col, row
        else:
            file, rank = col, 7 - row
        return chess.square(file, rank)

    # -- interaction ------------------------------------------------------
    def _on_click(self, event):
        square = self._square_at(event.x, event.y)
        if square is None:
            return

        board = self.app.board
        if self.app.selected is None:
            piece = board.piece_at(square)
            if piece and piece.color == board.turn:
                self.app.selected = square
                self.app.redraw()
            return

        if square == self.app.selected:
            self.app.selected = None
            self.app.redraw()
            return

        move = chess.Move(self.app.selected, square)
        # pawn promotion: default to queen
        if board.piece_at(self.app.selected) and \
                board.piece_at(self.app.selected).piece_type == chess.PAWN and \
                chess.square_rank(square) in (0, 7):
            move = chess.Move(self.app.selected, square, chess.QUEEN)

        if move in board.legal_moves:
            self.app.push_move(move)
        else:
            piece = board.piece_at(square)
            if piece and piece.color == board.turn:
                self.app.selected = square
            else:
                self.app.selected = None
            self.app.redraw()

    # -- drawing ----------------------------------------------------------
    def redraw(self):
        self.delete("all")
        board = self.app.board
        flipped = self.app.flipped

        # squares
        for row in range(8):
            for col in range(8):
                x0 = MARGIN + col * SQUARE
                y0 = MARGIN + row * SQUARE
                dark = (row + col) % 2 == 1
                self.create_rectangle(x0, y0, x0 + SQUARE, y0 + SQUARE,
                                      fill=DARK_SQ if dark else LIGHT_SQ,
                                      width=0)

        # coordinates
        files = "abcdefgh"
        for i in range(8):
            f = files[7 - i] if flipped else files[i]
            label = f
            x = MARGIN + i * SQUARE + SQUARE / 2
            self.create_text(x, MARGIN / 2, text=label,
                             fill=DIM, font=("Segoe UI", 9))
            self.create_text(x, BOARD_PX - MARGIN / 2, text=label,
                             fill=DIM, font=("Segoe UI", 9))
            rank = i + 1 if flipped else 8 - i
            y = MARGIN + i * SQUARE + SQUARE / 2
            self.create_text(MARGIN / 2, y, text=str(rank),
                             fill=DIM, font=("Segoe UI", 9))
            self.create_text(BOARD_PX - MARGIN / 2, y, text=str(rank),
                             fill=DIM, font=("Segoe UI", 9))

        # last move highlight
        if self.app.last_move:
            for sq in (self.app.last_move.from_square, self.app.last_move.to_square):
                self._tint_square(sq, HILIGHT)

        # selected square
        if self.app.selected is not None:
            self._tint_square(self.app.selected, SEL_RING)

        # legal move dots
        if self.app.selected is not None:
            for move in board.legal_moves:
                if move.from_square != self.app.selected:
                    continue
                x, y = self._center(move.to_square)
                if board.piece_at(move.to_square) or board.is_en_passant(move):
                    self.create_oval(x - SQUARE / 2 + 3, y - SQUARE / 2 + 3,
                                     x + SQUARE / 2 - 3, y + SQUARE / 2 - 3,
                                     outline=ACCENT, width=3)
                else:
                    self.create_oval(x - 7, y - 7, x + 7, y + 7,
                                     fill=ACCENT, outline="")

        # pieces
        for square in chess.SQUARES:
            piece = board.piece_at(square)
            if not piece:
                continue
            x, y = self._center(square)
            glyph = PIECE_GLYPHS[piece.symbol().upper()]
            if piece.color == chess.WHITE:
                self.create_text(x + 1, y + 2, text=glyph, fill="#5b5348",
                                 font=("Segoe UI Symbol", 40))
                self.create_text(x, y, text=glyph, fill="#fbfbfb",
                                 font=("Segoe UI Symbol", 40))
            else:
                self.create_text(x + 1, y + 2, text=glyph, fill="#0e0e0e",
                                 font=("Segoe UI Symbol", 40))
                self.create_text(x, y, text=glyph, fill="#1b1b1b",
                                 font=("Segoe UI Symbol", 40))

        # best-move arrow
        if self.app.best_move is not None:
            a = self._center(self.app.best_move.from_square)
            b = self._center(self.app.best_move.to_square)
            dx, dy = b[0] - a[0], b[1] - a[1]
            length = math.hypot(dx, dy) or 1
            ux, uy = dx / length, dy / length
            start = (a[0] + ux * SQUARE * 0.38, a[1] + uy * SQUARE * 0.38)
            end = (b[0] - ux * SQUARE * 0.30, b[1] - uy * SQUARE * 0.30)
            self.create_line(*start, *end, fill=ARROW, width=7,
                             arrow="last", arrowshape=(16, 20, 7),
                             capstyle="round", joinstyle="round")

    def _tint_square(self, square, colour):
        file = chess.square_file(square)
        rank = chess.square_rank(square)
        if self.app.flipped:
            col, row = 7 - file, rank
        else:
            col, row = file, 7 - rank
        x0 = MARGIN + col * SQUARE
        y0 = MARGIN + row * SQUARE
        self.create_rectangle(x0, y0, x0 + SQUARE, y0 + SQUARE,
                              fill=colour, outline="", stipple="gray50")
        self.create_rectangle(x0, y0, x0 + SQUARE, y0 + SQUARE,
                              outline=colour, width=2)


# --------------------------------------------------------------------------
# Main application
# --------------------------------------------------------------------------

LIMIT_CHOICES = ["1.0 s", "2.0 s", "3.0 s", "5.0 s", "10.0 s",
                 "Depth 18", "Depth 22", "Depth 26"]


class App(tk.Tk):
    def __init__(self, fen=None, engine_path=None, threads=6, hash_mb=1024,
                 flipped=False):
        super().__init__()
        self.title("Chess Position Analyzer")
        self.configure(bg=BG)
        self.geometry("1060x700")
        self.minsize(940, 640)

        self.board = chess.Board(fen) if fen else chess.Board()
        self.history = []
        self.selected = None
        self.last_move = None
        self.best_move = None
        self.flipped = flipped
        self.lines = {}
        self.gen = 0
        self.thinking = False
        self.threads = threads
        self.hash_mb = hash_mb

        self.engine_path = engine_path
        if self.engine_path is None:
            try:
                self.engine_path = find_engine()
            except FileNotFoundError:
                self.engine_path = None

        self.queue = queue.Queue()
        self.worker = EngineWorker(self.engine_path, threads=self.threads,
                                   hash_mb=self.hash_mb,
                                   out_queue=self.queue)
        self.worker.start()

        self._build_ui()
        self.board_view.redraw()
        if not self.engine_path:
            self.after(300, self._engine_missing_dialog)
        self.after(40, self._poll)
        self.after(60, self.request_analysis)

    def _engine_missing_dialog(self):
        messagebox.showerror(
            "Stockfish not found",
            "Chess Position Analyzer needs a Stockfish executable.\n\n"
            "Install Stockfish, then either\n"
            "  - put it on your PATH,\n"
            "  - set the STOCKFISH_PATH environment variable, or\n"
            "  - start with:  --engine C:\\path\\to\\stockfish.exe",
        )

    # -- UI ---------------------------------------------------------------
    def _build_ui(self):
        style = ttk.Style(self)
        try:
            style.theme_use("clam")
        except tk.TclError:
            pass
        style.configure("TFrame", background=BG)
        style.configure("Panel.TFrame", background=PANEL)
        style.configure("TLabel", background=BG, foreground=FG,
                        font=("Segoe UI", 10))
        style.configure("Panel.TLabel", background=PANEL, foreground=FG,
                        font=("Segoe UI", 10))
        style.configure("Dim.TLabel", background=PANEL, foreground=DIM,
                        font=("Segoe UI", 9))
        style.configure("Head.TLabel", background=PANEL, foreground=FG,
                        font=("Segoe UI Semibold", 11))
        style.configure("TButton", font=("Segoe UI", 9), padding=(10, 4))
        style.configure("TCombobox", font=("Segoe UI", 9))

        outer = ttk.Frame(self, style="TFrame")
        outer.pack(fill="both", expand=True, padx=12, pady=12)

        # ---- left: board + fen bar
        left = ttk.Frame(outer, style="TFrame")
        left.pack(side="left", fill="y")

        self.board_view = BoardView(left, self)
        self.board_view.pack()

        fen_row = ttk.Frame(left, style="TFrame")
        fen_row.pack(fill="x", pady=(10, 0))

        self.fen_var = tk.StringVar(value=self.board.fen())
        self.fen_entry = tk.Entry(fen_row, textvariable=self.fen_var,
                                  bg=PANEL, fg=FG, insertbackground=FG,
                                  relief="flat", font=("Consolas", 9))
        self.fen_entry.pack(fill="x", ipady=5)
        self.fen_entry.bind("<Return>", lambda _e: self.apply_fen_from_entry())

        btn_row = ttk.Frame(left, style="TFrame")
        btn_row.pack(fill="x", pady=(6, 0))
        ttk.Button(btn_row, text="Paste FEN", command=self.paste_fen).pack(side="left")
        ttk.Button(btn_row, text="Copy FEN", command=self.copy_fen).pack(side="left", padx=6)
        ttk.Button(btn_row, text="Flip", command=self.flip).pack(side="left")
        ttk.Button(btn_row, text="Undo", command=self.undo).pack(side="left", padx=6)
        ttk.Button(btn_row, text="New game", command=self.reset_board).pack(side="left")

        # ---- right: evaluation + lines
        right = ttk.Frame(outer, style="Panel.TFrame")
        right.pack(side="left", fill="both", expand=True, padx=(14, 0))

        head = ttk.Frame(right, style="Panel.TFrame")
        head.pack(fill="x", padx=12, pady=(12, 6))
        ttk.Label(head, text="Evaluation", style="Head.TLabel").pack(side="left")
        self.eval_label = ttk.Label(head, text="+0.00", style="Head.TLabel",
                                    foreground=ACCENT)
        self.eval_label.pack(side="right")

        body = ttk.Frame(right, style="Panel.TFrame")
        body.pack(fill="both", expand=True, padx=12)

        self.eval_bar = tk.Canvas(body, width=26, height=BOARD_PX - 120,
                                  bg="#101014", highlightthickness=0)
        self.eval_bar.pack(side="left", fill="y")

        self.lines_frame = ttk.Frame(body, style="Panel.TFrame")
        self.lines_frame.pack(side="left", fill="both", expand=True, padx=(10, 0))

        self.lines_text = tk.Text(self.lines_frame, bg=PANEL, fg=FG,
                                  relief="flat", borderwidth=0,
                                  highlightthickness=0, insertwidth=0,
                                  font=("Consolas", 9), wrap="word",
                                  selectbackground="#3a3a46", height=8)
        self.lines_text.pack(fill="both", expand=True)
        self.lines_text.tag_configure("num", foreground=DIM)
        self.lines_text.tag_configure("score", foreground=ACCENT)
        self.lines_text.tag_configure("waiting", foreground=DIM)
        self.lines_text.configure(state="disabled")

        # Read-only, but keep text selectable with the mouse / Ctrl+C.
        def _text_key(event):
            if event.state & 0x4 and event.keysym.lower() == "c":
                return None
            return "break"

        self.lines_text.bind("<Key>", _text_key)

        # status / settings
        bottom = ttk.Frame(right, style="Panel.TFrame")
        bottom.pack(fill="x", padx=12, pady=10)

        self.status = ttk.Label(bottom, text="starting engine...", style="Dim.TLabel")
        self.status.pack(side="left")

        self.limit_var = tk.StringVar(value="2.0 s")
        combo = ttk.Combobox(bottom, textvariable=self.limit_var, width=9,
                             values=LIMIT_CHOICES, state="readonly",
                             font=("Segoe UI", 9))
        combo.pack(side="right")
        combo.bind("<<ComboboxSelected>>", lambda _e: self.request_analysis())
        ttk.Label(bottom, text="think for", style="Dim.TLabel").pack(side="right",
                                                                    padx=(0, 6))

        info = ttk.Frame(right, style="Panel.TFrame")
        info.pack(fill="x", padx=12, pady=(0, 10))
        engine_name = "Stockfish" if self.engine_path else "engine not found"
        ttk.Label(info, style="Dim.TLabel",
                  text=f"{engine_name}  ·  {self.threads} threads"
                       f"  ·  {self.hash_mb} MB hash"
                       "   ·   click a piece, then a square, to explore").pack(anchor="w")

        # keys
        self.bind("<F>", lambda _e: self.flip())
        self.bind("<BackSpace>", lambda _e: self.undo())
        self.bind("<Control-v>", self._on_ctrl_v)
        self.bind("<Escape>", lambda _e: self._clear_selection())

    # -- actions ----------------------------------------------------------
    def _on_ctrl_v(self, event):
        if self.focus_get() is not self.fen_entry:
            self.paste_fen()
            return "break"

    def _clear_selection(self):
        self.selected = None
        self.board_view.redraw()

    def paste_fen(self):
        try:
            text = self.clipboard_get()
        except tk.TclError:
            self.status.configure(text="Clipboard is empty.")
            return
        self.fen_var.set(text.strip())
        self.apply_fen_from_entry()

    def copy_fen(self):
        self.clipboard_clear()
        self.clipboard_append(self.board.fen())
        self.status.configure(text="FEN copied to clipboard.")

    def apply_fen_from_entry(self):
        try:
            fen = parse_fen(self.fen_var.get())
        except ValueError as exc:
            self.status.configure(text=str(exc), foreground=BAD)
            return
        self.board = chess.Board(fen)
        self.history.clear()
        self.selected = None
        self.last_move = None
        self.best_move = None
        self.lines.clear()
        self.fen_var.set(fen)
        self.board_view.redraw()
        self.request_analysis()

    def push_move(self, move):
        self.history.append(self.board.fen())
        self.board.push(move)
        self.last_move = move
        self.selected = None
        self.best_move = None
        self.lines.clear()
        self.fen_var.set(self.board.fen())
        self.board_view.redraw()
        self.request_analysis()

    def undo(self):
        if not self.history:
            return
        self.board = chess.Board(self.history.pop())
        self.last_move = None
        self.selected = None
        self.best_move = None
        self.lines.clear()
        self.fen_var.set(self.board.fen())
        self.board_view.redraw()
        self.request_analysis()

    def reset_board(self):
        self.board = chess.Board()
        self.history.clear()
        self.last_move = None
        self.selected = None
        self.best_move = None
        self.lines.clear()
        self.fen_var.set(START_FEN)
        self.board_view.redraw()
        self.request_analysis()

    def flip(self):
        self.flipped = not self.flipped
        self.board_view.redraw()

    def redraw(self):
        self.board_view.redraw()

    # -- engine plumbing --------------------------------------------------
    def _current_limit(self):
        value = self.limit_var.get()
        if value.startswith("Depth"):
            return chess.engine.Limit(depth=int(value.split()[1]))
        return chess.engine.Limit(time=float(value.split()[0]))

    def request_analysis(self):
        if not self.engine_path:
            self.status.configure(
                text="Stockfish not found - use --engine or set STOCKFISH_PATH.",
                foreground=BAD)
            return
        if self.board.is_game_over():
            self.status.configure(text="Game over - nothing to analyse.")
            self.eval_label.configure(text="")
            self.lines.clear()
            self._render_lines()
            self.best_move = None
            self.board_view.redraw()
            return

        self.gen += 1
        self.lines.clear()
        self.best_move = None
        self.thinking = True
        self.status.configure(text="thinking...")
        self._render_lines()
        self.worker.submit({
            "fen": self.board.fen(),
            "limit": self._current_limit(),
            "gen": self.gen,
        })

    def _poll(self):
        try:
            while True:
                kind, gen, payload = self.queue.get_nowait()
                if kind == "fatal":
                    self.status.configure(text=str(gen), foreground=BAD)
                    messagebox.showerror("Chess Position Analyzer", str(gen))
                    continue
                if kind == "error":
                    if gen == self.gen:
                        self.status.configure(text=f"engine error: {gen}",
                                              foreground=BAD)
                    continue
                if gen != self.gen:
                    continue
                if kind == "info":
                    self._on_info(payload)
                elif kind == "done":
                    self.thinking = False
        except queue.Empty:
            pass
        self.after(40, self._poll)

    def _on_info(self, info):
        score = info.get("score")
        pv = info.get("pv") or []
        idx = (info.get("multipv") or 1) - 1
        if score is None or not pv or idx < 0:
            return

        self.lines[idx] = (score, pv)

        # best move arrow (first line only)
        if idx == 0:
            self.best_move = pv[0]
            self.board_view.redraw()

        # evaluation of the best line
        self.eval_label.configure(text=format_score(self.lines.get(0, (None,))[0]))
        self._draw_eval_bar(white_share(self.lines.get(0, (None,))[0]))

        self._render_lines()

        depth = info.get("depth")
        nodes = info.get("nodes")
        nps = info.get("nps")
        bits = []
        if depth:
            bits.append(f"depth {depth}")
        if nodes:
            bits.append(f"{nodes / 1e6:.2f}M nodes")
        if nps:
            bits.append(f"{nps / 1e6:.1f} Mn/s")
        if bits:
            self.status.configure(text="  ·  ".join(bits))

    def _render_lines(self):
        """Redraw the three principal variations in the read-only text box."""
        widget = self.lines_text
        widget.configure(state="normal")
        widget.delete("1.0", "end")

        for i in range(3):
            widget.insert("end", f"{i + 1}. ", "num")
            entry = self.lines.get(i)
            if not entry:
                widget.insert("end", "waiting for engine...\n\n", "waiting")
                continue

            score, pv = entry
            widget.insert("end", f"{format_score(score):>7}   ", "score")
            try:
                san = self.board.variation_san(pv[:14])
            except Exception:  # noqa: BLE001 - stale/illegal PV, show UCI
                san = " ".join(str(move) for move in pv[:14])
            widget.insert("end", san + "\n\n")

        widget.configure(state="disabled")

    def _draw_eval_bar(self, share):
        self.eval_bar.delete("all")
        height = int(self.eval_bar.winfo_height()) or BOARD_PX - 120
        width = int(self.eval_bar.winfo_width()) or 26
        self.eval_bar.create_rectangle(0, 0, width, height, fill="#0f0f13", width=0)
        white_h = int(height * max(0.02, min(0.98, share)))
        y0 = height - white_h
        self.eval_bar.create_rectangle(2, y0, width - 2, height - 2,
                                       fill="#f2f2f2", width=0)
        self.eval_bar.create_line(0, y0, width, y0, fill=ACCENT, width=2)


def build_parser():
    parser = argparse.ArgumentParser(
        prog="chess-position-analyzer",
        description="Analyse chess positions with Stockfish in a desktop window.",
    )
    parser.add_argument(
        "position", nargs="?", metavar="FEN",
        help="FEN string (or a Lichess analysis URL) to open with",
    )
    parser.add_argument(
        "--fen", dest="fen_option", metavar="FEN",
        help="same as the positional argument, for convenience",
    )
    parser.add_argument(
        "--engine", metavar="PATH",
        help="path to the Stockfish executable "
             "(or set STOCKFISH_PATH; otherwise auto-detected)",
    )
    parser.add_argument("--threads", type=int, default=6,
                        help="Stockfish threads (default: 6)")
    parser.add_argument("--hash", dest="hash_mb", type=int, default=1024,
                        help="Stockfish hash size in MB (default: 1024)")
    parser.add_argument("--flip", action="store_true",
                        help="show the board from Black's side")
    parser.add_argument("--version", action="version",
                        version=f"%(prog)s {__version__}")
    return parser


def main(argv=None):
    parser = build_parser()
    options = parser.parse_args(argv)

    raw = options.fen_option or options.position
    fen = None
    if raw:
        try:
            fen = parse_fen(raw)
        except ValueError as exc:
            print(f"warning: could not read FEN ({exc}); opening default position.",
                  file=sys.stderr)

    try:
        engine_path = find_engine(options.engine)
    except FileNotFoundError as exc:
        print(f"warning: {exc}", file=sys.stderr)
        engine_path = None

    app = App(fen=fen, engine_path=engine_path, threads=options.threads,
              hash_mb=options.hash_mb, flipped=options.flip)
    app.mainloop()


if __name__ == "__main__":
    main()
