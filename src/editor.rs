//! Board editor model: freely place and remove pieces, choose the side to
//! move, castling rights and an en passant square, then generate or validate
//! the resulting FEN.

use std::num::NonZeroU32;

use shakmaty::fen::Fen;
use shakmaty::{Bitboard, Board, CastlingMode, Chess, Color, Piece, Setup, Square};

use crate::position::{position_from_fen, position_to_fen, START_FEN};

/// Castling right indices used by [`BoardEditor::castling_enabled`].
pub const WHITE_KINGSIDE: usize = 0;
pub const WHITE_QUEENSIDE: usize = 1;
pub const BLACK_KINGSIDE: usize = 2;
pub const BLACK_QUEENSIDE: usize = 3;

fn home_square(name: &[u8]) -> Square {
    Square::from_ascii(name).expect("valid home square")
}

/// A board being edited, independent from the analysed game tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardEditor {
    pub board: Board,
    pub turn: Color,
    /// `[white kingside, white queenside, black kingside, black queenside]`.
    pub castling: [bool; 4],
    pub ep_square: Option<Square>,
    pub halfmoves: u32,
    pub fullmoves: u32,
}

impl Default for BoardEditor {
    fn default() -> Self {
        Self::starting()
    }
}

impl BoardEditor {
    /// Empty board, White to move, no castling or en passant rights.
    pub fn empty() -> Self {
        Self {
            board: Board::empty(),
            turn: Color::White,
            castling: [false; 4],
            ep_square: None,
            halfmoves: 0,
            fullmoves: 1,
        }
    }

    /// Standard starting position.
    pub fn starting() -> Self {
        Self::from_fen(START_FEN).expect("valid start FEN")
    }

    /// Edit a copy of an existing position.
    pub fn from_chess(pos: &Chess) -> Result<Self, String> {
        Self::from_fen(&position_to_fen(pos))
    }

    pub fn from_fen(fen: &str) -> Result<Self, String> {
        let parsed =
            Fen::from_ascii(fen.trim().as_bytes()).map_err(|e| format!("invalid FEN: {e}"))?;
        let setup: Setup = parsed.into_setup();
        let has = |name: &[u8]| setup.castling_rights.contains(home_square(name));
        Ok(Self {
            board: setup.board,
            turn: setup.turn,
            castling: [has(b"h1"), has(b"a1"), has(b"h8"), has(b"a8")],
            ep_square: setup.ep_square,
            halfmoves: setup.halfmoves,
            fullmoves: setup.fullmoves.get(),
        })
    }

    pub fn piece_at(&self, square: Square) -> Option<Piece> {
        self.board.piece_at(square)
    }

    /// Place `piece` on `square`, or remove whatever is there when `None`.
    pub fn place(&mut self, square: Square, piece: Option<Piece>) {
        match piece {
            Some(piece) => self.board.set_piece_at(square, piece),
            None => {
                let _ = self.board.remove_piece_at(square);
            }
        }
    }

    /// Clear every piece and drop castling/en passant rights.
    pub fn clear(&mut self) {
        self.board = Board::empty();
        self.castling = [false; 4];
        self.ep_square = None;
        self.halfmoves = 0;
    }

    /// Reset to the standard starting position.
    pub fn reset(&mut self) {
        *self = Self::starting();
    }

    pub fn castling_enabled(&self, white: bool, kingside: bool) -> bool {
        let index = match (white, kingside) {
            (true, true) => WHITE_KINGSIDE,
            (true, false) => WHITE_QUEENSIDE,
            (false, true) => BLACK_KINGSIDE,
            (false, false) => BLACK_QUEENSIDE,
        };
        self.castling[index]
    }

    pub fn set_castling(&mut self, white: bool, kingside: bool, enabled: bool) {
        let index = match (white, kingside) {
            (true, true) => WHITE_KINGSIDE,
            (true, false) => WHITE_QUEENSIDE,
            (false, true) => BLACK_KINGSIDE,
            (false, false) => BLACK_QUEENSIDE,
        };
        self.castling[index] = enabled;
    }

    fn setup(&self) -> Setup {
        let mut rights = Bitboard::EMPTY;
        if self.castling[WHITE_KINGSIDE] {
            rights.add(home_square(b"h1"));
        }
        if self.castling[WHITE_QUEENSIDE] {
            rights.add(home_square(b"a1"));
        }
        if self.castling[BLACK_KINGSIDE] {
            rights.add(home_square(b"h8"));
        }
        if self.castling[BLACK_QUEENSIDE] {
            rights.add(home_square(b"a8"));
        }
        Setup {
            board: self.board.clone(),
            turn: self.turn,
            castling_rights: rights,
            ep_square: self.ep_square,
            halfmoves: self.halfmoves,
            fullmoves: NonZeroU32::new(self.fullmoves.max(1)).expect("fullmoves >= 1"),
            ..Setup::empty()
        }
    }

    /// Best-effort FEN for display (unrepresentable extras are dropped).
    pub fn to_fen(&self) -> String {
        match Fen::try_from_setup(self.setup()) {
            Ok(fen) => fen.to_string(),
            Err(lossy) => lossy.ignore().to_string(),
        }
    }

    /// Validate the edited position as a legal standard-chess position and
    /// build a [`Chess`] from it. Castling rights must refer to real rooks.
    pub fn to_position(&self) -> Result<Chess, String> {
        let fen = Fen::try_from_setup(self.setup())
            .map_err(|_| "Castling rights need a rook on its home square.".to_owned())?;
        let pos = fen
            .into_position::<Chess>(CastlingMode::Standard)
            .map_err(|e| format!("Illegal position: {e}"))?;
        Ok(pos)
    }

    /// Convenience: the canonical FEN after validation.
    pub fn validated_fen(&self) -> Result<String, String> {
        Ok(position_to_fen(&self.to_position()?))
    }

    /// Apply an external FEN string to the editor.
    pub fn load_fen(&mut self, fen: &str) -> Result<(), String> {
        let pos = position_from_fen(fen)?;
        let editor = Self::from_chess(&pos)?;
        *self = editor;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::Role;

    fn sq(name: &str) -> Square {
        Square::from_ascii(name.as_bytes()).unwrap()
    }

    #[test]
    fn starting_position_round_trips() {
        let mut editor = BoardEditor::starting();
        assert_eq!(editor.turn, Color::White);
        assert_eq!(editor.castling, [true; 4]);
        assert_eq!(editor.ep_square, None);
        assert_eq!(editor.fullmoves, 1);
        assert_eq!(editor.validated_fen().unwrap(), START_FEN);
        assert_eq!(editor.to_fen(), START_FEN);
        assert_eq!(BoardEditor::default(), editor);

        editor.set_castling(true, true, false);
        editor.set_castling(false, false, false);
        assert_eq!(editor.castling, [false, true, true, false]);
        assert!(editor.to_fen().contains(" w Qk "));

        // Castling without the rook is rejected.
        editor.clear();
        editor.place(
            sq("e1"),
            Some(Piece {
                color: Color::White,
                role: Role::King,
            }),
        );
        editor.place(
            sq("e8"),
            Some(Piece {
                color: Color::Black,
                role: Role::King,
            }),
        );
        editor.set_castling(true, true, true);
        assert!(editor.to_position().is_err());
        assert!(editor.to_fen().contains("K"));
        editor.set_castling(true, true, false);
        assert_eq!(
            editor.validated_fen().unwrap(),
            "4k3/8/8/8/8/8/8/4K3 w - - 0 1"
        );
    }

    #[test]
    fn placing_and_removing_pieces_changes_the_fen() {
        let mut editor = BoardEditor::empty();
        editor.place(
            sq("e1"),
            Some(Piece {
                color: Color::White,
                role: Role::King,
            }),
        );
        editor.place(
            sq("e8"),
            Some(Piece {
                color: Color::Black,
                role: Role::King,
            }),
        );
        editor.place(
            sq("d4"),
            Some(Piece {
                color: Color::White,
                role: Role::Queen,
            }),
        );
        editor.turn = Color::Black;
        assert_eq!(
            editor.validated_fen().unwrap(),
            "4k3/8/8/8/3Q4/8/8/4K3 b - - 0 1"
        );
        assert_eq!(
            editor.piece_at(sq("d4")),
            Some(Piece {
                color: Color::White,
                role: Role::Queen
            })
        );
        editor.place(sq("d4"), None);
        assert_eq!(editor.piece_at(sq("d4")), None);
        assert!(!editor.to_fen().contains("8/3Q4/"));
        editor.place(sq("e8"), None);
        // Missing black king is illegal.
        assert!(editor.to_position().is_err());
    }

    #[test]
    fn en_passant_and_counters_are_editable() {
        let mut editor = BoardEditor::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 12").unwrap();
        assert_eq!(editor.ep_square, Some(sq("d6")));
        assert_eq!(editor.fullmoves, 12);
        assert!(editor.to_fen().contains(" w - d6 0 12"));
        editor.ep_square = Some(sq("e3"));
        editor.halfmoves = 3;
        editor.fullmoves = 20;
        assert!(editor.to_fen().contains(" w - e3 3 20"));
        editor.ep_square = None;
        assert!(editor.to_fen().contains(" w - - 3 20"));

        editor.load_fen(START_FEN).unwrap();
        assert_eq!(editor, BoardEditor::starting());
        assert!(editor.load_fen("not a fen").is_err());
    }

    #[test]
    fn custom_position_imports_into_editor() {
        let pos = position_from_fen("r3k2r/8/8/8/8/8/8/R3K2R w Kq - 2 9").unwrap();
        let mut editor = BoardEditor::from_chess(&pos).unwrap();
        assert_eq!(editor.castling, [true, false, false, true]);
        assert_eq!(editor.halfmoves, 2);
        assert_eq!(editor.fullmoves, 9);
        editor.set_castling(false, true, true);
        assert!(editor.to_fen().contains("Kkq"));
        assert!(editor.validated_fen().is_ok());
    }

    #[test]
    fn check_state_and_castling_helpers_cover_both_colors() {
        let mut editor = BoardEditor::empty();
        for white in [true, false] {
            for kingside in [true, false] {
                editor.set_castling(white, kingside, true);
                assert!(editor.castling_enabled(white, kingside));
                editor.set_castling(white, kingside, false);
                assert!(!editor.castling_enabled(white, kingside));
            }
        }
    }
}
