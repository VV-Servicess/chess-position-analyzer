//! Chess rules for the app: FEN conversion, click-to-move and SAN variations,
//! all backed by [`shakmaty`].

use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Move, Piece, Position, Role, Square};

/// Standard starting position.
pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// Maximum number of plies shown for each principal variation.
pub const PV_PLIES: usize = 14;

/// Parse and validate a FEN string into a standard-chess position.
pub fn position_from_fen(fen: &str) -> Result<Chess, String> {
    let parsed = Fen::from_ascii(fen.trim().as_bytes()).map_err(|e| format!("invalid FEN: {e}"))?;
    parsed
        .into_position::<Chess>(CastlingMode::Standard)
        .map_err(|e| format!("illegal position: {e}"))
}

/// Serialise a position as a canonical FEN.
pub fn position_to_fen(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Convert a UCI move string into a legal move for `pos`.
pub fn move_from_uci(pos: &Chess, uci: &str) -> Option<Move> {
    let parsed: UciMove = uci.parse().ok()?;
    parsed.to_move(pos).ok()
}

/// Render a UCI principal variation as SAN (`e4 e5 Nf3 ...`).
///
/// If any move in the line is illegal (for example a stale PV from a search
/// that was interrupted), the raw UCI moves are returned instead.
pub fn variation_san(pos: &Chess, pv: &[String], max_plies: usize) -> String {
    let plies = pv.iter().take(max_plies).collect::<Vec<_>>();
    if plies.is_empty() {
        return String::new();
    }

    let mut current = pos.clone();
    let mut rendered = Vec::with_capacity(plies.len());
    for uci in &plies {
        let Some(mv) = move_from_uci(&current, uci) else {
            return plies
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" ");
        };
        rendered.push(San::from_move(&current, mv).to_string());
        current = match current.play(mv) {
            Ok(next) => next,
            Err(_) => {
                return plies
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        };
    }
    rendered.join(" ")
}

/// A move that can be played from the currently selected square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegalTarget {
    pub to: Square,
    pub is_capture: bool,
}

/// Board plus interaction state (selection, last move, undo history, flip).
#[derive(Debug, Clone)]
pub struct GameState {
    pub pos: Chess,
    history: Vec<Chess>,
    pub selected: Option<Square>,
    pub last_move: Option<(Square, Square)>,
    pub flipped: bool,
}

impl GameState {
    pub fn new(pos: Chess, flipped: bool) -> Self {
        Self {
            pos,
            history: Vec::new(),
            selected: None,
            last_move: None,
            flipped,
        }
    }

    pub fn new_game(flipped: bool) -> Self {
        Self::new(
            position_from_fen(START_FEN).expect("valid start FEN"),
            flipped,
        )
    }

    pub fn fen(&self) -> String {
        position_to_fen(&self.pos)
    }

    pub fn white_to_move(&self) -> bool {
        self.pos.turn() == Color::White
    }

    pub fn piece_at(&self, sq: Square) -> Option<Piece> {
        self.pos.board().piece_at(sq)
    }

    pub fn is_game_over(&self) -> bool {
        self.pos.is_game_over()
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    /// Replace the position (new FEN, new game) and clear everything else.
    pub fn set_position(&mut self, pos: Chess) {
        self.pos = pos;
        self.history.clear();
        self.selected = None;
        self.last_move = None;
    }

    /// Legal destination squares for a piece on `from` (promotions collapsed to
    /// one entry per destination square).
    pub fn legal_targets(&self, from: Square) -> Vec<LegalTarget> {
        let mut targets: Vec<LegalTarget> = Vec::new();
        for mv in self.pos.legal_moves() {
            if mv.from() != Some(from) {
                continue;
            }
            let to = mv.to();
            if !targets.iter().any(|t| t.to == to) {
                targets.push(LegalTarget {
                    to,
                    is_capture: mv.is_capture(),
                });
            }
        }
        targets
    }

    /// Find the legal move from `from` to `to`; automatics promotions become
    /// queens, like the original Python app.
    pub fn find_move(&self, from: Square, to: Square) -> Option<Move> {
        let mut fallback = None;
        for mv in self.pos.legal_moves() {
            if mv.from() != Some(from) || mv.to() != to {
                continue;
            }
            match mv.promotion() {
                Some(Role::Queen) => return Some(mv),
                None => fallback = Some(mv),
                _ => {}
            }
        }
        fallback
    }

    /// Play a legal move, recording it for undo. Returns `false` if illegal.
    pub fn play_move(&mut self, mv: Move) -> bool {
        let previous = self.pos.clone();
        match self.pos.clone().play(mv) {
            Ok(next) => {
                self.history.push(previous);
                self.pos = next;
                self.last_move = mv.from().map(|from| (from, mv.to()));
                self.selected = None;
                true
            }
            Err(_) => false,
        }
    }

    /// Handle a click on `square`. Returns the move if one was played.
    pub fn click(&mut self, square: Square) -> Option<Move> {
        let Some(selected) = self.selected else {
            self.select_if_own(square);
            return None;
        };

        if selected == square {
            self.selected = None;
            return None;
        }

        if let Some(mv) = self.find_move(selected, square) {
            self.play_move(mv);
            return Some(mv);
        }

        // Not a legal destination: select another own piece, or deselect.
        self.selected = None;
        self.select_if_own(square);
        None
    }

    fn select_if_own(&mut self, square: Square) {
        if let Some(piece) = self.piece_at(square) {
            if piece.color == self.pos.turn() {
                self.selected = Some(square);
            }
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// Undo the last move, restoring the previous position.
    pub fn undo(&mut self) -> bool {
        match self.history.pop() {
            Some(previous) => {
                self.pos = previous;
                self.selected = None;
                self.last_move = None;
                true
            }
            None => false,
        }
    }

    /// Squares of a UCI move, if it is legal in the current position.
    pub fn move_squares(&self, uci: &str) -> Option<(Square, Square)> {
        let mv = move_from_uci(&self.pos, uci)?;
        mv.from().map(|from| (from, mv.to()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq(name: &str) -> Square {
        name.parse().expect("valid square")
    }

    fn after_start() -> GameState {
        GameState::new_game(false)
    }

    #[test]
    fn click_click_plays_a_move_and_undo_restores() {
        let mut game = after_start();
        assert!(game.click(sq("e2")).is_none());
        assert_eq!(game.selected, Some(sq("e2")));
        assert!(game
            .legal_targets(sq("e2"))
            .iter()
            .any(|t| t.to == sq("e4")));

        let played = game.click(sq("e4"));
        assert!(played.is_some());
        assert_eq!(game.selected, None);
        assert_eq!(game.last_move, Some((sq("e2"), sq("e4"))));
        assert_eq!(
            game.fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        assert!(!game.white_to_move());

        assert!(game.undo());
        assert_eq!(game.fen(), START_FEN);
        assert_eq!(game.last_move, None);
        assert!(!game.undo());
    }

    #[test]
    fn clicking_own_piece_switches_selection_and_illegal_target_deselects() {
        let mut game = after_start();
        game.click(sq("e2"));
        game.click(sq("d2"));
        assert_eq!(game.selected, Some(sq("d2")));
        game.click(sq("d7")); // opponent piece, not reachable
        assert_eq!(game.selected, None);
        assert_eq!(game.fen(), START_FEN);
    }

    #[test]
    fn knights_can_jump_and_captures_are_flagged() {
        let mut game = after_start();
        game.click(sq("g1"));
        let targets = game.legal_targets(sq("g1"));
        assert!(targets.iter().any(|t| t.to == sq("f3") && !t.is_capture));
        assert!(game.click(sq("f3")).is_some());

        let mut capture_game = GameState::new(
            position_from_fen("4k3/8/8/4p3/8/5N2/8/4K3 w - - 0 1").unwrap(),
            false,
        );
        capture_game.click(sq("f3"));
        let targets = capture_game.legal_targets(sq("f3"));
        assert!(targets.iter().any(|t| t.to == sq("e5") && t.is_capture));
        assert!(targets.iter().any(|t| t.to == sq("g5") && !t.is_capture));
    }

    #[test]
    fn pawn_promotion_defaults_to_queen() {
        let mut game = GameState::new(
            position_from_fen("4k3/P7/8/8/8/8/8/4K3 w - - 0 1").unwrap(),
            false,
        );
        game.click(sq("a7"));
        assert!(game.click(sq("a8")).is_some());
        let piece = game.piece_at(sq("a8")).unwrap();
        assert_eq!(piece.color, Color::White);
        assert_eq!(piece.role, Role::Queen);
    }

    #[test]
    fn en_passant_capture_is_flagged() {
        let game = GameState::new(
            position_from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap(),
            false,
        );
        let targets = game.legal_targets(sq("e5"));
        assert!(targets.iter().any(|t| t.to == sq("d6") && t.is_capture));
        assert_eq!(
            game.find_move(sq("e5"), sq("d6")).unwrap().capture(),
            Some(Role::Pawn)
        );
    }

    #[test]
    fn variation_is_rendered_in_san_and_falls_back_to_uci() {
        let pos = position_from_fen(START_FEN).unwrap();
        let pv: Vec<String> = ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(variation_san(&pos, &pv, PV_PLIES), "e4 e5 Nf3 Nc6 Bb5");

        let bad: Vec<String> = ["e2e5", "a7a6"].iter().map(|s| s.to_string()).collect();
        assert_eq!(variation_san(&pos, &bad, PV_PLIES), "e2e5 a7a6");
        assert_eq!(variation_san(&pos, &[], PV_PLIES), "");
    }

    #[test]
    fn detects_checkmate() {
        let game = GameState::new(
            position_from_fen("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3")
                .unwrap(),
            false,
        );
        assert!(game.is_game_over());
        assert!(position_from_fen("not a fen").is_err());
    }
}
