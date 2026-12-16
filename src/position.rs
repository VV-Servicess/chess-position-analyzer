//! Chess rules for the app: FEN conversion, move input, click-to-move, SAN
//! variations and the navigation timeline, all backed by [`shakmaty`].

use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{
    CastlingMode, Chess, Color, EnPassantMode, File, Move, Piece, Position, Role, Square,
};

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

/// Convert a SAN move (e.g. `Nf3`, `exd5`, `O-O`, `e8=Q#`) into a legal move.
pub fn move_from_san(pos: &Chess, san: &str) -> Option<Move> {
    let text = san.trim().replace('0', "O");
    if text.is_empty() {
        return None;
    }
    let parsed = SanPlus::from_ascii(text.as_bytes()).ok()?;
    parsed.san.to_move(pos).ok()
}

/// Parse a move typed by the user: UCI coordinate notation (`e2e4`, `e7e8q`)
/// or SAN (`Nf3`, `O-O`, `exd5`).
pub fn parse_move_input(pos: &Chess, input: &str) -> Option<Move> {
    let input = input.trim();
    move_from_uci(pos, input).or_else(|| move_from_san(pos, input))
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
        rendered.push(SanPlus::from_move(current.clone(), mv).to_string());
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

/// Destination square of a move for board display. For castling this is the
/// king's destination (`g1`/`c1`/...) rather than shakmaty's rook square.
pub fn move_target(mv: Move) -> Square {
    match mv {
        Move::Castle { king, rook } => {
            let file = if rook.file() > king.file() {
                File::new(6)
            } else {
                File::new(2)
            };
            Square::from_coords(file, king.rank())
        }
        _ => mv.to(),
    }
}

/// A move that can be played from the currently selected square.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegalTarget {
    pub to: Square,
    pub is_capture: bool,
}

/// A played move in the current mainline, used for the move list and PGNs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRecord {
    pub san: String,
    pub uci: String,
    pub from: Square,
    pub to: Square,
}

#[derive(Debug, Clone)]
struct TimelineNode {
    pos: Chess,
    last_move: Option<(Square, Square)>,
}

/// Board plus interaction state: selection and the full navigation timeline
/// (undo, redo and jumping to any move in a PGN).
#[derive(Debug, Clone)]
pub struct GameState {
    pub pos: Chess,
    nodes: Vec<TimelineNode>,
    cursor: usize,
    moves: Vec<MoveRecord>,
    pub selected: Option<Square>,
    pub last_move: Option<(Square, Square)>,
    pub flipped: bool,
    start_white_to_move: bool,
    start_fullmove: u32,
}

impl GameState {
    pub fn new(pos: Chess, flipped: bool) -> Self {
        let start_white_to_move = pos.turn() == Color::White;
        let start_fullmove = pos.fullmoves().get();
        Self {
            nodes: vec![TimelineNode {
                pos: pos.clone(),
                last_move: None,
            }],
            cursor: 0,
            moves: Vec::new(),
            pos,
            selected: None,
            last_move: None,
            flipped,
            start_white_to_move,
            start_fullmove,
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
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.nodes.len()
    }

    /// FEN of the starting position of the current timeline.
    pub fn start_fen(&self) -> String {
        position_to_fen(&self.nodes[0].pos)
    }

    /// FEN after every ply of the mainline, from the start position to the end.
    pub fn position_fens(&self) -> Vec<String> {
        self.nodes
            .iter()
            .map(|node| position_to_fen(&node.pos))
            .collect()
    }

    /// Whether White is to move after `ply` moves from the start position.
    pub fn white_to_move_at(&self, ply: usize) -> bool {
        if ply.is_multiple_of(2) {
            self.start_white_to_move
        } else {
            !self.start_white_to_move
        }
    }

    /// Number of moves played from the start position to the shown position.
    pub fn ply(&self) -> usize {
        self.cursor
    }

    /// Number of moves in the mainline (including moves available via redo).
    pub fn total_plies(&self) -> usize {
        self.nodes.len() - 1
    }

    /// The mainline move list.
    pub fn move_list(&self) -> &[MoveRecord] {
        &self.moves
    }

    /// Side that moved first in the starting position.
    pub fn start_white_to_move(&self) -> bool {
        self.start_white_to_move
    }

    /// Move number of the starting position (normally 1).
    pub fn start_fullmove(&self) -> u32 {
        self.start_fullmove
    }

    /// Replace the position (new FEN, new game) and clear the timeline.
    pub fn set_position(&mut self, pos: Chess) {
        self.start_white_to_move = pos.turn() == Color::White;
        self.start_fullmove = pos.fullmoves().get();
        self.nodes = vec![TimelineNode {
            pos: pos.clone(),
            last_move: None,
        }];
        self.cursor = 0;
        self.moves.clear();
        self.pos = pos;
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
            let to = move_target(mv);
            if !targets.iter().any(|t| t.to == to) {
                targets.push(LegalTarget {
                    to,
                    is_capture: mv.is_capture(),
                });
            }
        }
        targets
    }

    /// Find the legal move from `from` to `to`; automatic promotions become
    /// queens, like the original Python app.
    pub fn find_move(&self, from: Square, to: Square) -> Option<Move> {
        let mut fallback = None;
        for mv in self.pos.legal_moves() {
            if mv.from() != Some(from) || move_target(mv) != to {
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

    /// Play a legal move, recording it on the timeline. Any moves that were
    /// available via redo are discarded. Returns `false` if the move is illegal.
    pub fn play_move(&mut self, mv: Move) -> bool {
        let from = mv.from();
        let to = move_target(mv);
        let san = SanPlus::from_move(self.pos.clone(), mv).to_string();
        let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        let next = match self.pos.clone().play(mv) {
            Ok(next) => next,
            Err(_) => return false,
        };
        let last_move = from.map(|from| (from, to));

        self.nodes.truncate(self.cursor + 1);
        self.moves.truncate(self.cursor);
        self.nodes.push(TimelineNode {
            pos: next.clone(),
            last_move,
        });
        if let Some(from) = from {
            self.moves.push(MoveRecord { san, uci, from, to });
        }
        self.cursor += 1;
        self.pos = next;
        self.last_move = last_move;
        self.selected = None;
        true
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

    fn show_node(&mut self, index: usize) {
        self.cursor = index;
        self.pos = self.nodes[index].pos.clone();
        self.last_move = self.nodes[index].last_move;
        self.selected = None;
    }

    /// Step one move back. Returns `false` at the start position.
    pub fn undo(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        self.show_node(self.cursor - 1);
        true
    }

    /// Step one move forward along the timeline. Returns `false` at the end.
    pub fn redo(&mut self) -> bool {
        if self.cursor + 1 >= self.nodes.len() {
            return false;
        }
        self.show_node(self.cursor + 1);
        true
    }

    /// Jump to the position after `ply` moves from the start. Returns `true`
    /// when the shown position changed.
    pub fn go_to_ply(&mut self, ply: usize) -> bool {
        if ply >= self.nodes.len() || ply == self.cursor {
            return false;
        }
        self.show_node(ply);
        true
    }

    /// Squares of a UCI move, if it is legal in the current position.
    pub fn move_squares(&self, uci: &str) -> Option<(Square, Square)> {
        let mv = move_from_uci(&self.pos, uci)?;
        mv.from().map(|from| (from, move_target(mv)))
    }

    /// Play a move typed as UCI or SAN. Returns `true` when it was played.
    pub fn play_input(&mut self, input: &str) -> bool {
        let Some(mv) = parse_move_input(&self.pos, input) else {
            return false;
        };
        self.play_move(mv)
    }

    /// Squares of the first move of a PV, if it is legal in the current
    /// position. Used by the clickable engine lines.
    pub fn pv_first_move(&self, pv: &[String]) -> Option<Move> {
        let first = pv.first()?;
        move_from_uci(&self.pos, first)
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
        assert_eq!(game.ply(), 1);
        assert_eq!(game.move_list().len(), 1);
        assert_eq!(game.move_list()[0].san, "e4");
        assert_eq!(game.move_list()[0].uci, "e2e4");

        assert!(game.undo());
        assert_eq!(game.fen(), START_FEN);
        assert_eq!(game.last_move, None);
        assert_eq!(game.ply(), 0);
        assert!(!game.undo());
        assert!(game.can_redo());
        assert!(game.redo());
        assert_eq!(
            game.fen(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
        assert!(!game.redo());
        assert_eq!(game.move_list().len(), 1);
    }

    #[test]
    fn playing_after_undo_discards_the_redo_branch() {
        let mut game = after_start();
        assert!(game.play_input("e2e4"));
        assert!(game.play_input("e7e5"));
        assert!(game.undo());
        assert_eq!(game.total_plies(), 2);
        assert!(game.play_input("c7c5"));
        assert!(!game.can_redo());
        assert_eq!(game.total_plies(), 2);
        let san: Vec<&str> = game.move_list().iter().map(|m| m.san.as_str()).collect();
        assert_eq!(san, ["e4", "c5"]);
        assert!(game.go_to_ply(0));
        assert_eq!(game.fen(), START_FEN);
        assert!(game.go_to_ply(2));
        assert!(game.fen().contains("2p5/4P3"));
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
    fn castling_targets_are_the_king_destination() {
        let mut game = GameState::new(
            position_from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap(),
            false,
        );
        let targets = game.legal_targets(sq("e1"));
        assert!(targets.iter().any(|t| t.to == sq("g1")));
        assert!(targets.iter().any(|t| t.to == sq("c1")));
        assert!(!targets.iter().any(|t| t.to == sq("h1")));

        game.click(sq("e1"));
        assert!(game.click(sq("g1")).is_some());
        assert_eq!(game.last_move, Some((sq("e1"), sq("g1"))));
        assert_eq!(game.move_list()[0].san, "O-O");
        assert_eq!(game.move_list()[0].uci, "e1g1");
        assert!(game.undo());
        assert_eq!(game.move_squares("e1g1"), Some((sq("e1"), sq("g1"))));
        assert_eq!(game.move_squares("e1c1"), Some((sq("e1"), sq("c1"))));

        game.click(sq("e1"));
        assert!(game.click(sq("c1")).is_some());
        assert_eq!(game.last_move, Some((sq("e1"), sq("c1"))));
        assert_eq!(game.move_list()[0].san, "O-O-O");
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
        assert_eq!(game.move_list()[0].san, "a8=Q+");
        assert_eq!(game.move_list()[0].uci, "a7a8q");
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
    fn typed_moves_accept_uci_and_san() {
        let mut game = after_start();
        assert!(game.play_input("e2e4"));
        assert!(game.play_input("e7e5"));
        assert!(game.play_input("Ng1f3"));
        assert!(game.play_input("b8c6"));
        assert!(game.play_input("Bb5"));
        assert!(game.play_input("a6"));
        assert!(game.play_input("Ba4"));
        assert!(game.play_input("Nf6"));
        assert!(game.play_input("O-O"));
        assert!(game.play_input("Be7"));
        assert!(!game.play_input("not a move"));
        let san: Vec<&str> = game.move_list().iter().map(|m| m.san.as_str()).collect();
        assert_eq!(
            san,
            ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7"]
        );
        assert_eq!(game.pv_first_move(&["e2e4".to_owned()]), None); // not white's turn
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
