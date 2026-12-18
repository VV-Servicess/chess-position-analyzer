//! Chess rules for the app: FEN conversion, move input, click-to-move, SAN
//! variations and the navigation timeline, all backed by [`shakmaty`].
//!
//! The timeline is a move tree: `children[0]` of every node is the mainline
//! continuation, siblings are analysis branches. The public navigation helpers
//! (`undo`, `redo`, `go_to_ply`, `move_list`, `position_fens`) follow the
//! mainline, while the branch helpers (`siblings`, `children_of`,
//! `show_node_index`, `promote_to_mainline`, comments and NAGs) power the
//! variation UI.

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
    /// Move that led to this node (`None` for the root).
    mv: Option<MoveRecord>,
    parent: Option<usize>,
    /// Continuations: `children[0]` is the mainline, the rest are variations.
    children: Vec<usize>,
    depth: usize,
    comment: String,
    nags: Vec<String>,
}

/// Board plus interaction state and the move tree (mainline, variations,
/// comments and NAGs).
#[derive(Debug, Clone)]
pub struct GameState {
    pub pos: Chess,
    nodes: Vec<TimelineNode>,
    cursor: usize,
    /// Cached mainline node indices (root..tip).
    mainline: Vec<usize>,
    /// Cached moves of the mainline.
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
                mv: None,
                parent: None,
                children: Vec::new(),
                depth: 0,
                comment: String::new(),
                nags: Vec::new(),
            }],
            mainline: vec![0],
            moves: Vec::new(),
            cursor: 0,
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
        self.nodes[self.cursor].parent.is_some()
    }

    /// True when the current position has a continuation (mainline or branch).
    pub fn can_redo(&self) -> bool {
        !self.nodes[self.cursor].children.is_empty()
    }

    /// FEN of the starting position of the current timeline.
    pub fn start_fen(&self) -> String {
        position_to_fen(&self.nodes[0].pos)
    }

    /// FEN after every ply of the mainline, from the start position to the end.
    pub fn position_fens(&self) -> Vec<String> {
        self.mainline
            .iter()
            .map(|&node| position_to_fen(&self.nodes[node].pos))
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

    /// Number of moves from the start position to the shown position (depth in
    /// the tree, even when exploring a variation).
    pub fn ply(&self) -> usize {
        self.nodes[self.cursor].depth
    }

    /// Number of moves in the mainline.
    pub fn total_plies(&self) -> usize {
        self.mainline.len() - 1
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

    /// Replace the position (new FEN, new game) and clear the tree.
    pub fn set_position(&mut self, pos: Chess) {
        self.start_white_to_move = pos.turn() == Color::White;
        self.start_fullmove = pos.fullmoves().get();
        self.nodes = vec![TimelineNode {
            pos: pos.clone(),
            last_move: None,
            mv: None,
            parent: None,
            children: Vec::new(),
            depth: 0,
            comment: String::new(),
            nags: Vec::new(),
        }];
        self.mainline = vec![0];
        self.moves.clear();
        self.cursor = 0;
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

    fn rebuild_mainline(&mut self) {
        self.mainline.clear();
        let mut index = 0usize;
        self.mainline.push(index);
        while let Some(&child) = self.nodes[index].children.first() {
            self.mainline.push(child);
            index = child;
        }
        self.moves = self
            .mainline
            .iter()
            .skip(1)
            .filter_map(|&node| self.nodes[node].mv.clone())
            .collect();
    }

    fn node_for_move(&self, parent: usize, uci: &str) -> Option<usize> {
        self.nodes[parent].children.iter().copied().find(|&child| {
            self.nodes[child]
                .mv
                .as_ref()
                .is_some_and(|record| record.uci == uci)
        })
    }

    fn insert_child(&mut self, parent: usize, mv: Move, san: String, uci: String) -> Option<usize> {
        let parent_pos = self.nodes.get(parent)?.pos.clone();
        let next = parent_pos.play(mv).ok()?;
        let from = mv.from();
        let to = move_target(mv);
        let last_move = from.map(|from| (from, to));
        let depth = self.nodes[parent].depth + 1;
        let index = self.nodes.len();
        self.nodes.push(TimelineNode {
            pos: next,
            last_move,
            mv: from.map(|from| MoveRecord { san, uci, from, to }),
            parent: Some(parent),
            children: Vec::new(),
            depth,
            comment: String::new(),
            nags: Vec::new(),
        });
        self.nodes[parent].children.push(index);
        Some(index)
    }

    /// Play a legal move from the current position. If the same move already
    /// exists as a continuation it is followed instead of duplicated; otherwise
    /// a new node is created and made the preferred continuation, keeping any
    /// previous continuation as an analysis branch. Returns `false` if the move
    /// is illegal.
    pub fn play_move(&mut self, mv: Move) -> bool {
        let san = SanPlus::from_move(self.pos.clone(), mv).to_string();
        let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        if self.pos.clone().play(mv).is_err() {
            return false;
        }
        if let Some(existing) = self.node_for_move(self.cursor, &uci) {
            self.show_node(existing);
            return true;
        }
        let parent = self.cursor;
        let Some(index) = self.insert_child(parent, mv, san, uci) else {
            return false;
        };
        // The newly played move becomes the preferred continuation; old
        // continuations stay reachable as variations.
        self.nodes[parent].children.retain(|&child| child != index);
        self.nodes[parent].children.insert(0, index);
        self.rebuild_mainline();
        self.show_node(index);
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

    /// Show an arbitrary node of the tree (including variations). Returns
    /// `true` when the shown position changed.
    pub fn show_node_index(&mut self, node: usize) -> bool {
        if node >= self.nodes.len() || node == self.cursor {
            return false;
        }
        self.show_node(node);
        true
    }

    /// Step one move back towards the start. Returns `false` at the start.
    pub fn undo(&mut self) -> bool {
        let Some(parent) = self.nodes[self.cursor].parent else {
            return false;
        };
        self.show_node(parent);
        true
    }

    /// Step one move forward along the preferred continuation. Returns `false`
    /// at the end of the line.
    pub fn redo(&mut self) -> bool {
        let Some(&child) = self.nodes[self.cursor].children.first() else {
            return false;
        };
        self.show_node(child);
        true
    }

    /// Jump to the position after `ply` moves of the mainline. Returns `true`
    /// when the shown position changed.
    pub fn go_to_ply(&mut self, ply: usize) -> bool {
        let Some(&node) = self.mainline.get(ply) else {
            return false;
        };
        if node == self.cursor {
            return false;
        }
        self.show_node(node);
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

    // -- tree, variation and annotation API -------------------------------

    /// Index of the node currently shown.
    pub fn cursor_node(&self) -> usize {
        self.cursor
    }

    pub fn parent_of(&self, node: usize) -> Option<usize> {
        self.nodes.get(node).and_then(|n| n.parent)
    }

    /// Continuations from `node`; the first child is the mainline.
    pub fn children_of(&self, node: usize) -> &[usize] {
        self.nodes
            .get(node)
            .map(|n| n.children.as_slice())
            .unwrap_or(&[])
    }

    /// All continuations of the current node's parent (including the current
    /// node when it is not the root).
    pub fn siblings_of_current(&self) -> &[usize] {
        match self.nodes[self.cursor].parent {
            Some(parent) => self.children_of(parent),
            None => &[],
        }
    }

    /// SAN of the move leading to `node`.
    pub fn san_at(&self, node: usize) -> Option<&str> {
        self.nodes
            .get(node)
            .and_then(|n| n.mv.as_ref())
            .map(|mv| mv.san.as_str())
    }

    /// Move record leading to `node`.
    pub fn move_at(&self, node: usize) -> Option<&MoveRecord> {
        self.nodes.get(node).and_then(|n| n.mv.as_ref())
    }

    /// Depth (move count from the start) of `node`.
    pub fn depth_of(&self, node: usize) -> usize {
        self.nodes.get(node).map(|n| n.depth).unwrap_or(0)
    }

    /// Index of the mainline node at `ply`, if `ply` is in range.
    pub fn mainline_node(&self, ply: usize) -> Option<usize> {
        self.mainline.get(ply).copied()
    }

    /// Position of `node` on the mainline, if it lies on it.
    pub fn mainline_index_of(&self, node: usize) -> Option<usize> {
        self.mainline.iter().position(|&n| n == node)
    }

    /// Node indices of the current line from the root to the cursor.
    pub fn current_path(&self) -> Vec<usize> {
        let mut path = Vec::new();
        let mut node = Some(self.cursor);
        while let Some(index) = node {
            path.push(index);
            node = self.nodes[index].parent;
        }
        path.reverse();
        path
    }

    /// Moves of the current line (root..cursor), including variations.
    pub fn current_line(&self) -> Vec<MoveRecord> {
        self.current_path()
            .into_iter()
            .skip(1)
            .filter_map(|node| self.nodes[node].mv.clone())
            .collect()
    }

    /// UCI moves of the current line (root..cursor).
    pub fn current_line_uci(&self) -> Vec<String> {
        self.current_line().into_iter().map(|m| m.uci).collect()
    }

    /// Move `node` (and its ancestors) to the front of their parents' child
    /// lists so the line through `node` becomes the mainline.
    pub fn promote_to_mainline(&mut self, node: usize) -> bool {
        if node >= self.nodes.len() {
            return false;
        }
        let mut child = node;
        let mut changed = false;
        while let Some(parent) = self.nodes[child].parent {
            let children = &mut self.nodes[parent].children;
            if children.first().copied() != Some(child) {
                children.retain(|&c| c != child);
                children.insert(0, child);
                changed = true;
            }
            child = parent;
        }
        if changed {
            self.rebuild_mainline();
        }
        changed
    }

    /// True when `ancestor` is `node` or lies on its path to the root.
    pub fn is_ancestor(&self, ancestor: usize, node: usize) -> bool {
        let mut current = Some(node);
        while let Some(index) = current {
            if index == ancestor {
                return true;
            }
            current = self.nodes.get(index).and_then(|n| n.parent);
        }
        false
    }

    /// Remove an analysis branch that does not contain the shown node.
    pub fn delete_branch(&mut self, node: usize) -> bool {
        if node == 0 || node >= self.nodes.len() || self.is_ancestor(node, self.cursor) {
            return false;
        }
        let Some(parent) = self.nodes[node].parent else {
            return false;
        };
        let before = self.nodes[parent].children.len();
        self.nodes[parent].children.retain(|&child| child != node);
        if self.nodes[parent].children.len() == before {
            return false;
        }
        self.rebuild_mainline();
        true
    }

    /// Comment attached to `node` (usually the last move of the line).
    pub fn comment_at(&self, node: usize) -> &str {
        self.nodes
            .get(node)
            .map(|n| n.comment.as_str())
            .unwrap_or("")
    }

    pub fn set_comment_at(&mut self, node: usize, comment: impl Into<String>) {
        if let Some(target) = self.nodes.get_mut(node) {
            target.comment = comment.into();
        }
    }

    pub fn nags_at(&self, node: usize) -> &[String] {
        self.nodes
            .get(node)
            .map(|n| n.nags.as_slice())
            .unwrap_or(&[])
    }

    pub fn set_nags_at(&mut self, node: usize, nags: Vec<String>) {
        if let Some(target) = self.nodes.get_mut(node) {
            target.nags = nags;
        }
    }

    /// Comment of the currently shown node.
    pub fn current_comment(&self) -> &str {
        self.comment_at(self.cursor)
    }

    /// Create a new child of `parent` by appending (used when importing PGN
    /// trees, where children already arrive in mainline-first order).
    pub fn import_move(&mut self, parent: usize, mv: Move) -> Option<usize> {
        if parent >= self.nodes.len() {
            return None;
        }
        let san = SanPlus::from_move(self.nodes[parent].pos.clone(), mv).to_string();
        let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        self.insert_child(parent, mv, san, uci)
    }

    /// Recompute caches after a batch of [`GameState::import_move`] calls.
    pub fn finish_import(&mut self, cursor: Option<usize>) {
        self.rebuild_mainline();
        let target = cursor.unwrap_or(0).min(self.nodes.len().saturating_sub(1));
        self.show_node(target);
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
    fn new_move_after_undo_becomes_mainline_and_old_line_stays_a_branch() {
        let mut game = after_start();
        assert!(game.play_input("e2e4"));
        assert!(game.play_input("e7e5"));
        assert!(game.undo());
        assert!(game.play_input("c7c5"));
        // e4 node now has two children: c5 (mainline) and e5 (variation).
        let e4_node = game.mainline_node(1).unwrap();
        let children = game.children_of(e4_node).to_vec();
        assert_eq!(children.len(), 2);
        assert_eq!(game.san_at(children[0]), Some("c5"));
        assert_eq!(game.san_at(children[1]), Some("e5"));
        assert!(game.children_of(children[1]).is_empty());

        // Following the old line does not change the mainline.
        assert!(game.show_node_index(children[1]));
        assert_eq!(game.current_line_uci(), ["e2e4", "e7e5"]);
        assert_eq!(game.total_plies(), 2);
        let mainline: Vec<&str> = game.move_list().iter().map(|m| m.san.as_str()).collect();
        assert_eq!(mainline, ["e4", "c5"]);

        // Promoting the branch makes it the mainline.
        assert!(game.promote_to_mainline(children[1]));
        let mainline: Vec<&str> = game.move_list().iter().map(|m| m.san.as_str()).collect();
        assert_eq!(mainline, ["e4", "e5"]);
        assert_eq!(game.cursor_node(), children[1]);
        assert_eq!(game.children_of(e4_node)[0], children[1]);
    }

    #[test]
    fn replaying_an_existing_branch_move_reuses_the_node() {
        let mut game = after_start();
        assert!(game.play_input("e2e4"));
        assert!(game.play_input("e7e5"));
        assert!(game.undo());
        assert!(game.play_input("c7c5"));
        assert!(game.undo());
        let e4_node = game.cursor_node();
        let before = game.children_of(e4_node).len();
        assert!(game.play_input("e7e5"));
        assert_eq!(game.children_of(e4_node).len(), before);
        assert_eq!(game.san_at(game.cursor_node()), Some("e5"));
        // The mainline is still e4 c5.
        let mainline: Vec<&str> = game.move_list().iter().map(|m| m.san.as_str()).collect();
        assert_eq!(mainline, ["e4", "c5"]);
    }

    #[test]
    fn comments_nags_and_branch_deletion() {
        let mut game = after_start();
        game.play_input("e2e4");
        let root = 0;
        game.set_comment_at(0, "root note");
        game.play_input("e7e5");
        let e5_node = game.cursor_node();
        game.set_nags_at(e5_node, vec!["?!".to_owned()]);
        game.undo();
        game.play_input("c7c5");
        assert_eq!(game.san_at(e5_node), Some("e5"));
        assert_eq!(game.nags_at(e5_node), ["?!"]);
        // Deleting a branch that is not on the cursor path works.
        assert!(game.delete_branch(e5_node));
        assert_eq!(game.children_of(1).len(), 1);
        // Deleting the cursor or its ancestors is refused.
        assert!(!game.delete_branch(game.cursor_node()));
        assert!(!game.delete_branch(root));
        assert!(!game.delete_branch(1));
        assert_eq!(game.start_fen(), START_FEN);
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
