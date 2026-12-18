//! PGN import and export.
//!
//! The reader handles standard PGN files with headers, comments, NAGs, nested
//! variations, move numbers and several games per file. Every game is kept as
//! a tree so analysis branches, comments and NAGs survive a save/reload cycle.
//! Moves are validated with [`shakmaty`].

use shakmaty::san::SanPlus;
use shakmaty::{Chess, Move, Position};

use crate::position::{position_from_fen, GameState, START_FEN};

/// One game read from a PGN file.
#[derive(Debug, Clone)]
pub struct PgnGame {
    /// Header tags in file order (e.g. `Event`, `White`, `Black`, `Result`).
    pub headers: Vec<(String, String)>,
    /// Starting position (the `FEN` header, or the standard start position).
    pub start: Chess,
    /// Mainline moves in order (kept for simple consumers and tests).
    pub moves: Vec<PgnMove>,
    /// Full game tree including variations, comments and NAGs. Node 0 is the
    /// starting position; `children[0]` of each node is the mainline.
    pub tree: Vec<PgnNode>,
}

#[derive(Debug, Clone)]
pub struct PgnMove {
    /// Canonical SAN for the move.
    pub san: String,
    pub mv: Move,
}

/// One node of an imported PGN move tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgnNode {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// Move that produced this node (`None` for the root).
    pub mv: Option<Move>,
    pub san: String,
    pub comment: String,
    pub nags: Vec<String>,
}

impl PgnGame {
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// Short human-readable label, e.g. `Carlsen, Magnus - Nepomniachtchi, Ian (1-0)`.
    pub fn label(&self) -> String {
        let white = self.header("White").unwrap_or("White");
        let black = self.header("Black").unwrap_or("Black");
        let result = self.header("Result").unwrap_or("*");
        let event = self.header("Event").filter(|e| !e.is_empty() && *e != "?");
        let base = format!("{white} - {black} ({result})");
        match event {
            Some(event) => format!("{base} · {event}"),
            None => base,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.headers.is_empty() && self.moves.is_empty()
    }

    /// Number of variations (non-mainline moves) in the game tree.
    pub fn variation_count(&self) -> usize {
        self.tree
            .len()
            .saturating_sub(1)
            .saturating_sub(self.moves.len())
    }
}

/// Convert a NAG token to its glyph when one of the standard six is meant.
pub fn nag_glyph(nag: &str) -> &str {
    match nag {
        "$1" => "!",
        "$2" => "?",
        "$3" => "!!",
        "$4" => "??",
        "$5" => "!?",
        "$6" => "?!",
        other => other,
    }
}

/// Canonical stored form of a NAG: standard numeric NAGs become their glyphs,
/// other numeric NAGs stay as `$n`, glyph suffixes stay as-is.
pub fn canonical_nag(raw: &str) -> String {
    let raw = raw.trim();
    match raw {
        "$1" => "!".to_owned(),
        "$2" => "?".to_owned(),
        "$3" => "!!".to_owned(),
        "$4" => "??".to_owned(),
        "$5" => "!?".to_owned(),
        "$6" => "?!".to_owned(),
        other => other.to_owned(),
    }
}

fn parse_header(line: &str) -> Option<(String, String)> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    let split = inner.find(|c: char| c.is_whitespace())?;
    let key = inner[..split].trim();
    let rest = inner[split..].trim();
    if key.is_empty() {
        return None;
    }
    let value = rest.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next) => out.push(next),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    Some((key.to_owned(), out))
}

/// True when the movetext currently ends with a game termination marker
/// outside comments and variations.
fn ends_with_result(text: &str) -> bool {
    let trimmed = text.trim_end();
    for marker in ["1/2-1/2", "1-0", "0-1", "*"] {
        if let Some(before) = trimmed.strip_suffix(marker) {
            if before.is_empty()
                || before
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_whitespace() || c == '}' || c == ')')
            {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    Comment(String),
    Nag(String),
    OpenParen,
    CloseParen,
}

/// Split movetext into tokens, keeping comments, NAGs and variation markers.
fn movetext_tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    let mut brace_depth = 0u32;
    let mut comment = String::new();
    let mut line_comment = false;

    fn flush(current: &mut String, tokens: &mut Vec<Token>) {
        if !current.is_empty() {
            tokens.push(Token::Word(std::mem::take(current)));
        }
    }

    while let Some(c) = chars.next() {
        if line_comment {
            if c == '\n' {
                line_comment = false;
            }
            continue;
        }
        if brace_depth > 0 {
            match c {
                '{' => {
                    brace_depth += 1;
                    comment.push(c);
                }
                '}' => {
                    brace_depth -= 1;
                    if brace_depth == 0 {
                        tokens.push(Token::Comment(std::mem::take(&mut comment)));
                    } else {
                        comment.push(c);
                    }
                }
                _ => comment.push(c),
            }
            continue;
        }
        match c {
            '{' => {
                flush(&mut current, &mut tokens);
                brace_depth = 1;
                comment.clear();
            }
            '}' => {}
            ';' => {
                flush(&mut current, &mut tokens);
                line_comment = true;
            }
            '(' => {
                flush(&mut current, &mut tokens);
                tokens.push(Token::OpenParen);
            }
            ')' => {
                flush(&mut current, &mut tokens);
                tokens.push(Token::CloseParen);
            }
            '$' => {
                flush(&mut current, &mut tokens);
                let mut digits = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_digit() {
                        digits.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !digits.is_empty() {
                    tokens.push(Token::Nag(format!("${digits}")));
                }
            }
            c if c.is_whitespace() => flush(&mut current, &mut tokens),
            c => current.push(c),
        }
    }
    if brace_depth > 0 && !comment.trim().is_empty() {
        tokens.push(Token::Comment(comment));
    }
    flush(&mut current, &mut tokens);
    tokens
}

/// Strip a leading move number (`12.`, `12...`) from a token. Returns the
/// remainder, which can be empty.
fn strip_move_number(token: &str) -> &str {
    let digits = token.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return token;
    }
    let rest = &token[digits..];
    let dots = rest.chars().take_while(|c| *c == '.').count();
    if dots == 0 {
        return token;
    }
    &rest[dots..]
}

fn is_result_token(token: &str) -> bool {
    matches!(token, "1-0" | "0-1" | "1/2-1/2" | "*")
}

fn parse_game(headers: Vec<(String, String)>, movetext: &str) -> Result<PgnGame, String> {
    let fen = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("FEN"))
        .map(|(_, v)| v.as_str())
        .unwrap_or(START_FEN);
    let start =
        position_from_fen(fen).map_err(|e| format!("invalid FEN header in PGN ({fen}): {e}"))?;

    let mut nodes = vec![PgnNode {
        parent: None,
        children: Vec::new(),
        mv: None,
        san: String::new(),
        comment: String::new(),
        nags: Vec::new(),
    }];
    let mut positions = vec![start.clone()];
    let mut current = 0usize;
    let mut restore_stack: Vec<usize> = Vec::new();

    for token in movetext_tokens(movetext) {
        match token {
            Token::Comment(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if nodes[current].comment.is_empty() {
                    nodes[current].comment = trimmed.to_owned();
                } else {
                    nodes[current].comment.push(' ');
                    nodes[current].comment.push_str(trimmed);
                }
            }
            Token::Nag(raw) => {
                nodes[current].nags.push(canonical_nag(&raw));
            }
            Token::OpenParen => {
                restore_stack.push(current);
                // A variation is an alternative to the move just played, so it
                // starts from the position before that move.
                current = nodes[current].parent.unwrap_or(current);
            }
            Token::CloseParen => {
                if let Some(restore) = restore_stack.pop() {
                    current = restore;
                }
            }
            Token::Word(raw) => {
                if is_result_token(&raw) {
                    continue;
                }
                let token = strip_move_number(&raw);
                if token.is_empty() || is_result_token(token) || token.starts_with('$') {
                    continue;
                }
                let suffix_len = token
                    .chars()
                    .rev()
                    .take_while(|c| *c == '!' || *c == '?')
                    .count();
                let (core, suffix) = token.split_at(token.len() - suffix_len);
                if core.is_empty() {
                    if !suffix.is_empty() {
                        nodes[current].nags.push(canonical_nag(suffix));
                    }
                    continue;
                }
                if core == "--" || core == "Z0" {
                    continue;
                }
                let san_text = core.replace('0', "O");
                let parsed = SanPlus::from_ascii(san_text.as_bytes())
                    .map_err(|_| format!("unreadable move '{raw}' in PGN"))?;
                let mv = parsed
                    .san
                    .to_move(&positions[current])
                    .map_err(|_| format!("illegal move '{raw}' in PGN"))?;
                let san = SanPlus::from_move(positions[current].clone(), mv).to_string();
                let next = positions[current]
                    .clone()
                    .play(mv)
                    .map_err(|_| format!("illegal move '{raw}' in PGN"))?;
                let index = nodes.len();
                nodes.push(PgnNode {
                    parent: Some(current),
                    children: Vec::new(),
                    mv: Some(mv),
                    san,
                    comment: String::new(),
                    nags: Vec::new(),
                });
                positions.push(next);
                nodes[current].children.push(index);
                current = index;
                if !suffix.is_empty() {
                    nodes[current].nags.push(canonical_nag(suffix));
                }
            }
        }
    }

    let mut moves = Vec::new();
    let mut node = 0usize;
    while let Some(&child) = nodes[node].children.first() {
        if let Some(mv) = nodes[child].mv {
            moves.push(PgnMove {
                san: nodes[child].san.clone(),
                mv,
            });
        }
        node = child;
    }

    Ok(PgnGame {
        headers,
        start,
        moves,
        tree: nodes,
    })
}

/// Parse all games in a PGN file.
pub fn parse_pgn(text: &str) -> Result<Vec<PgnGame>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut games = Vec::new();
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut movetext = String::new();

    let flush = |headers: &mut Vec<(String, String)>,
                 movetext: &mut String,
                 games: &mut Vec<PgnGame>|
     -> Result<(), String> {
        if headers.is_empty() && movetext.trim().is_empty() {
            return Ok(());
        }
        let game = parse_game(std::mem::take(headers), movetext)?;
        movetext.clear();
        if !game.is_empty() {
            games.push(game);
        }
        Ok(())
    };

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = parse_header(line) {
            if !movetext.trim().is_empty() {
                flush(&mut headers, &mut movetext, &mut games)?;
            }
            headers.push(header);
            continue;
        }
        movetext.push_str(line);
        movetext.push('\n');
        if ends_with_result(&movetext) {
            flush(&mut headers, &mut movetext, &mut games)?;
        }
    }
    flush(&mut headers, &mut movetext, &mut games)?;

    if games.is_empty() {
        return Err("no games found in the PGN file".to_owned());
    }
    Ok(games)
}

/// Build a [`GameState`] (complete with variations, comments and NAGs) from an
/// imported PGN game. The cursor ends on the last move of the mainline.
pub fn pgn_to_game_state(game: &PgnGame, flipped: bool) -> GameState {
    let mut state = GameState::new(game.start.clone(), flipped);
    state.set_comment_at(
        0,
        game.tree
            .first()
            .map(|n| n.comment.clone())
            .unwrap_or_default(),
    );
    state.set_nags_at(
        0,
        game.tree
            .first()
            .map(|n| n.nags.clone())
            .unwrap_or_default(),
    );
    let mut map = vec![0usize; game.tree.len()];
    for (index, node) in game.tree.iter().enumerate().skip(1) {
        let Some(mv) = node.mv else { continue };
        let parent = node.parent.and_then(|p| map.get(p)).copied().unwrap_or(0);
        let Some(imported) = state.import_move(parent, mv) else {
            continue;
        };
        map[index] = imported;
        state.set_comment_at(imported, node.comment.clone());
        state.set_nags_at(imported, node.nags.clone());
    }
    let tip = state.mainline_node(state.total_plies()).unwrap_or(0);
    state.finish_import(Some(tip));
    state
}

/// Serialise the current game tree (mainline plus every variation, comments
/// and NAGs) as PGN. Headers from an imported PGN are preserved; missing
/// mandatory tags get defaults.
pub fn game_to_pgn(state: &GameState, headers: &[(String, String)]) -> String {
    let (tags, result) = build_tags(headers, &state.start_fen());
    let mut out = write_tags(&tags);
    let mut exporter = Exporter::new(state);
    exporter.emit_tree();
    out.push_str(&exporter.finish(&result));
    out
}

/// Serialise only the currently shown line (root to cursor), without analysis
/// branches, as a standalone PGN (used by "Copy current line as PGN").
pub fn current_line_to_pgn(state: &GameState, headers: &[(String, String)]) -> String {
    let (tags, result) = build_tags(headers, &state.start_fen());
    let mut out = write_tags(&tags);
    let mut exporter = Exporter::new(state);
    let path = state.current_path();
    exporter.emit_path(&path);
    out.push_str(&exporter.finish(&result));
    out
}

fn build_tags(headers: &[(String, String)], start_fen: &str) -> (Vec<(String, String)>, String) {
    let mut tags: Vec<(String, String)> = headers.to_vec();

    let mandatory = [
        ("Event", "Chess Position Analyzer"),
        ("Site", "?"),
        ("Date", "????.??.??"),
        ("Round", "?"),
        ("White", "?"),
        ("Black", "?"),
        ("Result", "*"),
    ];
    for (key, default) in mandatory {
        if !tags.iter().any(|(k, _)| k.eq_ignore_ascii_case(key)) {
            tags.push((key.to_owned(), default.to_owned()));
        }
    }

    // Add SetUp/FEN when the game did not start from the standard position.
    tags.retain(|(k, _)| !k.eq_ignore_ascii_case("SetUp") && !k.eq_ignore_ascii_case("FEN"));
    if start_fen != START_FEN {
        tags.push(("SetUp".to_owned(), "1".to_owned()));
        tags.push(("FEN".to_owned(), start_fen.to_owned()));
    }

    let result = tags
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Result"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("*")
        .to_owned();
    (tags, result)
}

fn write_tags(tags: &[(String, String)]) -> String {
    let mut out = String::new();
    for (key, value) in tags {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("[{key} \"{escaped}\"]\n"));
    }
    out.push('\n');
    out
}

/// Move-number context for a move played from `depth` plies into the line.
fn numbering(depth: usize, start_white: bool, start_fullmove: u32) -> (u32, bool) {
    let depth = depth as u32;
    let white = if start_white {
        depth.is_multiple_of(2)
    } else {
        !depth.is_multiple_of(2)
    };
    let number = if start_white {
        start_fullmove + depth / 2
    } else {
        start_fullmove + depth.div_ceil(2)
    };
    (number, white)
}

/// Wrapped PGN movetext writer for a [`GameState`] tree.
struct Exporter<'a> {
    state: &'a GameState,
    out: String,
    line: String,
    start_white: bool,
    start_fullmove: u32,
    suppress_space: bool,
}

impl<'a> Exporter<'a> {
    fn new(state: &'a GameState) -> Self {
        Self {
            state,
            out: String::new(),
            line: String::new(),
            start_white: state.start_white_to_move(),
            start_fullmove: state.start_fullmove(),
            suppress_space: false,
        }
    }

    fn word(&mut self, token: &str) {
        let extra = if self.suppress_space { 0 } else { 1 };
        if !self.line.is_empty() && self.line.chars().count() + extra + token.chars().count() > 78 {
            self.out.push_str(self.line.trim_end());
            self.out.push('\n');
            self.line.clear();
            self.suppress_space = false;
        }
        if !self.line.is_empty() && !self.suppress_space {
            self.line.push(' ');
        }
        self.line.push_str(token);
        self.suppress_space = false;
    }

    fn open_paren(&mut self) {
        // A space separates a variation from the move before it.
        if !self.line.is_empty() {
            self.word("(");
        } else {
            self.line.push('(');
        }
        self.suppress_space = true;
    }

    fn close_paren(&mut self) {
        self.line.push(')');
        self.suppress_space = false;
    }

    fn emit_move(&mut self, node: usize, at_branch_start: bool) {
        // `depth_of` counts the move itself; numbering is based on the plies
        // played before it.
        let depth = self.state.depth_of(node).saturating_sub(1);
        let (number, white) = numbering(depth, self.start_white, self.start_fullmove);
        if white {
            self.word(&format!("{number}."));
        } else if at_branch_start {
            self.word(&format!("{number}..."));
        }

        let mut san = self.state.san_at(node).unwrap_or("").to_owned();
        let mut raw_nags = Vec::new();
        for nag in self.state.nags_at(node) {
            let glyph = nag_glyph(nag);
            if glyph.starts_with('$') {
                raw_nags.push(glyph.to_owned());
            } else {
                san.push_str(glyph);
            }
        }
        self.word(&san);
        for nag in raw_nags {
            self.word(&nag);
        }

        let comment = self
            .state
            .comment_at(node)
            .trim()
            .replace(['\r', '\n'], " ");
        if !comment.is_empty() {
            self.word(&format!("{{{comment}}}"));
        }
    }

    fn emit_tree(&mut self) {
        self.emit_line_from(0);
    }

    /// Emit the preferred line starting at `start` (a position node), with
    /// every alternative continuation written as a parenthesised variation.
    fn emit_line_from(&mut self, start: usize) {
        let mut parent = start;
        let mut branch_start = true;
        loop {
            let children = self.state.children_of(parent).to_vec();
            let Some(&main_child) = children.first() else {
                break;
            };
            self.emit_move(main_child, branch_start);
            branch_start = false;
            for &alternative in &children[1..] {
                self.open_paren();
                self.emit_variation(alternative);
                self.close_paren();
            }
            parent = main_child;
        }
    }

    /// Emit a single variation branch starting with the alternative move
    /// `first`, including any nested variations below it.
    fn emit_variation(&mut self, first: usize) {
        self.emit_move(first, true);
        let mut parent = first;
        loop {
            let children = self.state.children_of(parent).to_vec();
            let Some(&main_child) = children.first() else {
                break;
            };
            self.emit_move(main_child, false);
            for &alternative in &children[1..] {
                self.open_paren();
                self.emit_variation(alternative);
                self.close_paren();
            }
            parent = main_child;
        }
    }

    /// Emit a single root-to-cursor line (no variations).
    fn emit_path(&mut self, path: &[usize]) {
        let mut first = true;
        for &node in path.iter().skip(1) {
            self.emit_move(node, first);
            first = false;
        }
    }

    fn finish(mut self, result: &str) -> String {
        self.word(result);
        self.out.push_str(self.line.trim_end());
        self.out.push('\n');
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> &'static str {
        r#"[Event "Test Open"]
[Site "?"]
[Date "2026.12.15"]
[Round "1"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]

1. e4 e5 2. Nf3 {a comment} Nc6 3. Bb5 (3. Bc4 Bc5 (3... Nf6)) 3... a6
4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O
9. h3 Nb8 10. d4 Nbd7 1-0
"#
    }

    #[test]
    fn parses_headers_comments_and_variations() {
        let games = parse_pgn(sample()).unwrap();
        assert_eq!(games.len(), 1);
        let game = &games[0];
        assert_eq!(game.header("White"), Some("Alice"));
        assert_eq!(game.header("Result"), Some("1-0"));
        assert!(game.label().contains("Alice - Bob (1-0)"));
        let san: Vec<&str> = game.moves.iter().map(|m| m.san.as_str()).collect();
        assert_eq!(
            san,
            [
                "e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7", "Re1", "b5",
                "Bb3", "d6", "c3", "O-O", "h3", "Nb8", "d4", "Nbd7"
            ]
        );
    }

    #[test]
    fn parses_nested_variations_comments_and_nags() {
        let games = parse_pgn(sample()).unwrap();
        let tree = &games[0].tree;
        // The Nf3 node carries the comment.
        let nf3 = tree.iter().find(|n| n.san == "Nf3").expect("Nf3 node");
        assert_eq!(nf3.comment, "a comment");
        // After 2... Nc6 there are two continuations: Bb5 (mainline) and Bc4.
        let nc6 = tree.iter().position(|n| n.san == "Nc6").unwrap();
        let children: Vec<&str> = tree[nc6]
            .children
            .iter()
            .map(|&c| tree[c].san.as_str())
            .collect();
        assert_eq!(children, ["Bb5", "Bc4"]);
        // Bc4 branch has Bc5, and Bc5 has the nested 3... Nf6 alternative.
        let bc4 = tree[nc6].children[1];
        assert_eq!(tree[bc4].san, "Bc4");
        let bc4_children: Vec<&str> = tree[bc4]
            .children
            .iter()
            .map(|&c| tree[c].san.as_str())
            .collect();
        assert_eq!(bc4_children, ["Bc5", "Nf6"]);
        assert!(games[0].variation_count() >= 3);

        let annotated = "[Event \"x\"]\n\n1. e4! e5?! 2. Nf3 $14 (2. Bc4 $1 {bishop}) *\n";
        let games = parse_pgn(annotated).unwrap();
        let tree = &games[0].tree;
        let e4 = tree.iter().find(|n| n.san == "e4").unwrap();
        assert_eq!(e4.nags, ["!"]);
        let e5 = tree.iter().find(|n| n.san == "e5").unwrap();
        assert_eq!(e5.nags, ["?!"]);
        let nf3 = tree.iter().find(|n| n.san == "Nf3").unwrap();
        assert_eq!(nf3.nags, ["$14"]);
        let bc4 = tree.iter().find(|n| n.san == "Bc4").unwrap();
        assert_eq!(bc4.nags, ["!"]);
        assert_eq!(bc4.comment, "bishop");
    }

    #[test]
    fn parses_multiple_games_and_split_move_numbers() {
        let text = r#"[White "A"]
[Black "B"]
[Result "*"]

1.e4 e5 2.Nf3 Nc6 *

[White "C"]
[Black "D"]
[Result "0-1"]

1. d4 d5 2. c4 e6 0-1
"#;
        let games = parse_pgn(text).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].moves.len(), 4);
        assert_eq!(games[0].moves[0].san, "e4");
        assert_eq!(games[1].moves.len(), 4);
        assert_eq!(games[1].moves[3].san, "e6");
        assert_eq!(games[1].header("White"), Some("C"));
    }

    #[test]
    fn uses_fen_header_and_rejects_illegal_moves() {
        let text = "[SetUp \"1\"]\n[FEN \"4k3/P7/8/8/8/8/8/4K3 w - - 0 1\"]\n\n1. a8=Q+ 1-0\n";
        let games = parse_pgn(text).unwrap();
        assert_eq!(games[0].moves[0].san, "a8=Q+");
        assert_eq!(
            crate::position::position_to_fen(&games[0].start),
            "4k3/P7/8/8/8/8/8/4K3 w - - 0 1"
        );

        let bad = "[Event \"x\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bb5 Qxg1 0-1\n";
        let err = parse_pgn(bad).unwrap_err();
        assert!(err.contains("Qxg1"), "{err}");

        let bad_variation = "[Event \"x\"]\n\n1. e4 (1. e5) e5 *\n";
        assert!(parse_pgn(bad_variation).is_err());
    }

    #[test]
    fn empty_text_is_an_error() {
        assert!(parse_pgn("   \n").is_err());
        assert!(parse_pgn("[Event \"Empty\"]\n\n*\n").is_ok());
    }

    #[test]
    fn exports_timeline_as_pgn_and_round_trips() {
        let mut state = GameState::new_game(false);
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"] {
            assert!(state.play_input(mv));
        }
        let headers = vec![
            ("Event".to_owned(), "Study".to_owned()),
            ("White".to_owned(), "Me".to_owned()),
            ("Black".to_owned(), "You".to_owned()),
            ("Result".to_owned(), "*".to_owned()),
        ];
        let pgn = game_to_pgn(&state, &headers);
        assert!(pgn.contains("[Event \"Study\"]"));
        assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6 3. Bb5 *"));
        let parsed = parse_pgn(&pgn).unwrap();
        let san: Vec<&str> = parsed[0].moves.iter().map(|m| m.san.as_str()).collect();
        assert_eq!(san, ["e4", "e5", "Nf3", "Nc6", "Bb5"]);
    }

    #[test]
    fn export_from_black_to_move_start_uses_ellipsis_and_setup() {
        let pos = position_from_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
            .unwrap();
        let mut state = GameState::new(pos, false);
        assert!(state.play_input("e7e5"));
        assert!(state.play_input("g1f3"));
        let pgn = game_to_pgn(&state, &[]);
        assert!(pgn.contains("[SetUp \"1\"]"));
        assert!(pgn.contains("[FEN \""));
        assert!(pgn.contains("1... e5 2. Nf3 *"));
    }

    #[test]
    fn preserves_variations_comments_and_nags_across_save_reload() {
        let games = parse_pgn(sample()).unwrap();
        let headers = games[0].headers.clone();
        let mut state = pgn_to_game_state(&games[0], false);
        // The loaded tree has the same branch structure (Bb5 and Bc4 branch
        // after 2... Nc6).
        assert_eq!(state.children_of(state.mainline_node(4).unwrap()).len(), 2);
        // Add our own branch and annotations; the new move becomes the
        // preferred continuation and the old e5 line stays as a variation.
        assert!(state.go_to_ply(1)); // after e4
        assert!(state.play_input("c7c5"));
        state.set_comment_at(state.cursor_node(), "Sicilian");
        state.set_nags_at(state.cursor_node(), vec!["!?".to_owned()]);

        fn flat(text: &str) -> String {
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        }
        let pgn = game_to_pgn(&state, &headers);
        let flat_pgn = flat(&pgn);
        assert!(flat_pgn.contains("(1... e5"), "{pgn}");
        assert!(flat_pgn.contains("{a comment}"), "{pgn}");
        assert!(flat_pgn.contains("(3. Bc4 Bc5 (3... Nf6))"), "{pgn}");
        let reparsed = parse_pgn(&pgn).unwrap();
        let again = pgn_to_game_state(&reparsed[0], false);
        let mainline: Vec<&str> = again.move_list().iter().map(|m| m.san.as_str()).collect();
        assert_eq!(&mainline[..2], ["e4", "c5"]);
        assert_eq!(
            again.comment_at(again.mainline_node(2).unwrap()),
            "Sicilian"
        );
        assert_eq!(again.nags_at(again.mainline_node(2).unwrap()), ["!?"]);
        // The original Nf3 comment survived inside the e5 variation.
        assert!(again
            .current_path()
            .iter()
            .all(|&node| again.san_at(node) != Some("a comment")));
        let pgn_again = game_to_pgn(&again, &headers);
        let flat_again = flat(&pgn_again);
        assert!(flat_again.contains("{a comment}"), "{pgn_again}");
        assert!(
            flat_again.contains("(3. Bc4 Bc5 (3... Nf6))"),
            "{pgn_again}"
        );
        assert!(
            flat_again.contains("1... e5 2. Nf3 {a comment} Nc6"),
            "{pgn_again}"
        );
    }

    #[test]
    fn current_line_export_contains_only_the_shown_line() {
        let mut state = GameState::new_game(false);
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            assert!(state.play_input(mv));
        }
        // Add a branch earlier in the game; exporting the current line from
        // the branch must not include the abandoned mainline.
        let mut branch = GameState::new_game(false);
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            assert!(branch.play_input(mv));
        }
        assert!(branch.go_to_ply(1));
        assert!(branch.play_input("c7c5"));
        let mut state2 = GameState::new_game(false);
        for mv in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            assert!(state2.play_input(mv));
        }
        state2.set_comment_at(state2.cursor_node(), "two knights");
        let pgn = current_line_to_pgn(&state2, &[]);
        assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6 {two knights} *"), "{pgn}");
        assert!(!pgn.contains('('));
        let parsed = parse_pgn(&pgn).unwrap();
        let san: Vec<&str> = parsed[0].moves.iter().map(|m| m.san.as_str()).collect();
        assert_eq!(san, ["e4", "e5", "Nf3", "Nc6"]);
        // A line ending in a variation (after c5 instead of e5) exports only
        // that shown line.
        let branch_pgn = current_line_to_pgn(&branch, &[]);
        let parsed = parse_pgn(&branch_pgn).unwrap();
        let san: Vec<&str> = parsed[0].moves.iter().map(|m| m.san.as_str()).collect();
        assert_eq!(san, ["e4", "c5"]);
        assert!(!branch_pgn.contains("e5"), "{branch_pgn}");
    }

    #[test]
    fn annotated_pgn_markdown_comment_and_escaping_round_trip() {
        let text = "[Event \"Q \\\"quote\\\"\"]\n\n1. e4 {note one} e5 1-0\n";
        let games = parse_pgn(text).unwrap();
        assert_eq!(games[0].header("Event"), Some("Q \"quote\""));
        let state = pgn_to_game_state(&games[0], false);
        assert_eq!(
            state.comment_at(state.mainline_node(1).unwrap()),
            "note one"
        );
        let pgn = game_to_pgn(&state, &games[0].headers);
        assert!(pgn.contains("[Event \"Q \\\"quote\\\"\"]"));
        assert!(pgn.contains("{note one}"));
    }
}
