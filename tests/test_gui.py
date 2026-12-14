"""GUI tests.

Skipped automatically when tkinter, a display, or Stockfish is unavailable.
The tests drive the board widget directly instead of using the mouse.
"""

import chess
import pytest

import position_analyzer as pa

tk = pytest.importorskip("tkinter")


def _engine_path():
    try:
        return pa.find_engine()
    except FileNotFoundError:
        return None


ENGINE = _engine_path()

pytestmark = pytest.mark.skipif(ENGINE is None, reason="Stockfish not installed")


class FakeEvent:
    def __init__(self, x, y):
        self.x = x
        self.y = y


@pytest.fixture(scope="module")
def app():
    try:
        application = pa.App(engine_path=ENGINE, threads=2, hash_mb=64)
    except tk.TclError as exc:  # no display available
        pytest.skip(f"no display: {exc}")
    application.withdraw()
    yield application
    application.worker.stop()
    application.worker.join(timeout=5)
    application.destroy()


@pytest.fixture
def fresh(app):
    app.reset_board()
    app.flipped = False
    app.selected = None
    app.last_move = None
    app.limit_var.set("1.0 s")
    return app


def click(app, square):
    x, y = app.board_view._center(square)
    app.board_view._on_click(FakeEvent(x, y))


def test_click_click_plays_a_move(fresh):
    click(fresh, chess.E2)
    assert fresh.selected == chess.E2
    click(fresh, chess.E4)
    assert fresh.board.piece_at(chess.E4) is not None
    assert fresh.board.piece_at(chess.E2) is None
    assert fresh.board.turn == chess.BLACK
    assert fresh.fen_var.get() == fresh.board.fen()


def test_undo_restores_previous_position(fresh):
    click(fresh, chess.E2)
    click(fresh, chess.E4)
    fresh.undo()
    assert fresh.board.fen() == chess.STARTING_FEN
    assert fresh.history == []


def test_illegal_move_is_ignored(fresh):
    click(fresh, chess.E2)
    click(fresh, chess.E5)
    assert fresh.board.fen() == chess.STARTING_FEN


def test_clicking_own_piece_reselects(fresh):
    click(fresh, chess.E2)
    click(fresh, chess.G1)
    assert fresh.selected == chess.G1


def test_pawn_promotes_to_queen(fresh):
    fresh.board = chess.Board("8/P7/8/8/8/8/8/K6k w - - 0 1")
    fresh.history.clear()
    fresh.selected = None
    click(fresh, chess.A7)
    click(fresh, chess.A8)
    assert fresh.board.piece_at(chess.A8).symbol() == "Q"


def test_flip_preserves_square_mapping(fresh):
    for flipped in (False, True):
        fresh.flipped = flipped
        x, y = fresh.board_view._center(chess.A8)
        assert fresh.board_view._square_at(x, y) == chess.A8


def test_fen_entry_accepts_lichess_url(fresh):
    fresh.fen_var.set("https://lichess.org/analysis/standard/"
                      "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/"
                      "PPPP1PPP/RNBQK2R_b_KQkq_-_3_3")
    fresh.apply_fen_from_entry()
    assert fresh.board.turn == chess.BLACK
    assert fresh.board.piece_at(chess.C4).symbol() == "B"


def test_game_over_position_is_not_analysed(fresh):
    fresh.board = chess.Board("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1")
    fresh.request_analysis()
    assert fresh.status.cget("text") == "Game over - nothing to analyse."
