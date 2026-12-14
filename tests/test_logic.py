"""Tests that do not need a display."""

import os
import sys

import chess
import chess.engine
import pytest

import position_analyzer as pa

START = chess.STARTING_FEN


# --------------------------------------------------------------------------
# FEN parsing
# --------------------------------------------------------------------------

def test_parse_plain_fen():
    assert pa.parse_fen(START) == START


def test_parse_fen_surrounded_by_text():
    text = ("position after 1. e4, see "
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1 "
            "for details")
    assert pa.parse_fen(text) == chess.Board(
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1").fen()


def test_parse_lichess_analysis_url():
    url = ("https://lichess.org/analysis/standard/"
           "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R_b_KQkq_-_3_3")
    board = chess.Board(pa.parse_fen(url))
    assert board.turn == chess.BLACK
    assert board.piece_at(chess.C4).symbol() == "B"


def test_parse_fen_only_piece_placement_gets_defaults():
    fen = pa.parse_fen("4k3/8/8/8/8/8/8/4K3")
    assert fen.endswith(" w - - 0 1")


@pytest.mark.parametrize("text", ["", "   ", "no fen here", "hello world"])
def test_parse_fen_rejects_garbage(text):
    with pytest.raises(ValueError):
        pa.parse_fen(text)


# --------------------------------------------------------------------------
# Score formatting
# --------------------------------------------------------------------------

def test_format_score_centipawns():
    score = chess.engine.PovScore(chess.engine.Cp(35), chess.WHITE)
    assert pa.format_score(score) == "+0.35"


def test_format_score_always_from_white_perspective():
    # Black is a rook up, and it is Black's turn to move.
    score = chess.engine.PovScore(chess.engine.Cp(500), chess.BLACK)
    assert pa.format_score(score) == "-5.00"


def test_format_score_mate():
    positive = chess.engine.PovScore(chess.engine.Mate(3), chess.WHITE)
    negative = chess.engine.PovScore(chess.engine.Mate(-3), chess.WHITE)
    assert pa.format_score(positive) == "#3"
    assert pa.format_score(negative) == "-#3"


def test_format_score_none():
    assert pa.format_score(None) == "..."


def test_white_share_bounds():
    assert pa.white_share(None) == 0.5
    assert pa.white_share(chess.engine.PovScore(chess.engine.Mate(1), chess.WHITE)) == 1.0
    assert pa.white_share(chess.engine.PovScore(chess.engine.Mate(-1), chess.WHITE)) == 0.0
    equal = pa.white_share(chess.engine.PovScore(chess.engine.Cp(0), chess.WHITE))
    assert abs(equal - 0.5) < 1e-6
    white_better = pa.white_share(chess.engine.PovScore(chess.engine.Cp(400), chess.WHITE))
    assert white_better > 0.75


# --------------------------------------------------------------------------
# Engine discovery
# --------------------------------------------------------------------------

def test_find_engine_uses_environment(monkeypatch):
    monkeypatch.setenv("STOCKFISH_PATH", sys.executable)
    assert pa.find_engine() == sys.executable


def test_find_engine_explicit_missing_file():
    with pytest.raises(FileNotFoundError):
        pa.find_engine(os.path.join(os.sep, "definitely", "not", "stockfish"))


def test_find_engine_explicit_executable(monkeypatch, tmp_path):
    fake = tmp_path / "stockfish"
    fake.write_text("#!/bin/sh\n")
    fake.chmod(0o755)
    assert pa.find_engine(str(fake)) == str(fake)


# --------------------------------------------------------------------------
# Real engine integration (skipped when Stockfish is not installed)
# --------------------------------------------------------------------------

def _engine_path():
    try:
        return pa.find_engine()
    except FileNotFoundError:
        return None


@pytest.mark.skipif(_engine_path() is None, reason="Stockfish not installed")
def test_engine_returns_a_best_move():
    engine_path = _engine_path()
    engine = chess.engine.SimpleEngine.popen_uci(engine_path)
    try:
        engine.configure({"Threads": 2, "Hash": 128})
        board = chess.Board("r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/"
                            "PPPP1PPP/RNBQK2R b KQkq - 3 3")
        infos = engine.analyse(board, chess.engine.Limit(depth=10), multipv=3)
    finally:
        engine.quit()

    assert len(infos) == 3
    for info in infos:
        assert info["pv"]
        assert info["score"].pov(chess.WHITE) is not None
        # The principal variation must be playable from this position.
        board_copy = board.copy()
        for move in info["pv"][:4]:
            board_copy.push(move)
