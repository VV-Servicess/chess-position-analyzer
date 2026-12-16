//! PGN import and export.
//!
//! The reader handles standard PGN files with headers, comments, NAGs,
//! nested variations (ignored: only the mainline is imported), move numbers
//! and several games per file. Moves are validated with [`shakmaty`].

use shakmaty::san::SanPlus;
use shakmaty::{Chess, Position};

use crate::position::{position_from_fen, GameState, START_FEN};

/// One game read from a PGN file.
#[derive(Debug, Clone)]
pub struct PgnGame {
    /// Header tags in file order (e.g. `Event`, `White`, `Black`, `Result`).
    pub headers: Vec<(String, String)>,
    /// Starting position (the `FEN` header, or the standard start position).
    pub start: Chess,
    /// Mainline moves in order.
    pub moves: Vec<PgnMove>,
}

#[derive(Debug, Clone)]
pub struct PgnMove {
    /// Canonical SAN for the move.
    pub san: String,
    pub mv: shakmaty::Move,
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

/// Split movetext into tokens, dropping comments and variations.
fn movetext_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut brace_depth = 0u32;
    let mut paren_depth = 0u32;
    let mut line_comment = false;

    let flush = |current: &mut String, tokens: &mut Vec<String>| {
        if !current.is_empty() {
            tokens.push(std::mem::take(current));
        }
    };

    for c in text.chars() {
        if line_comment {
            if c == '\n' {
                line_comment = false;
            }
            continue;
        }
        if brace_depth > 0 {
            match c {
                '{' => brace_depth += 1,
                '}' => brace_depth -= 1,
                _ => {}
            }
            if brace_depth == 0 {
                flush(&mut current, &mut tokens);
            }
            continue;
        }
        match c {
            '{' => {
                flush(&mut current, &mut tokens);
                brace_depth = 1;
            }
            ';' => {
                flush(&mut current, &mut tokens);
                line_comment = true;
            }
            '(' => {
                flush(&mut current, &mut tokens);
                paren_depth += 1;
            }
            ')' => {
                flush(&mut current, &mut tokens);
                paren_depth = paren_depth.saturating_sub(1);
            }
            _ if paren_depth > 0 => {}
            c if c.is_whitespace() => flush(&mut current, &mut tokens),
            c => current.push(c),
        }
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
    let mut start_pos = start.clone();
    let mut moves = Vec::new();

    for raw in movetext_tokens(movetext) {
        let mut token = raw.as_str();
        if is_result_token(token)
            || token.starts_with('$')
            || token.chars().all(|c| c == '!' || c == '?')
        {
            continue;
        }
        token = strip_move_number(token);
        if token.is_empty() || is_result_token(token) {
            continue;
        }
        let token = token.trim_end_matches(['!', '?']);
        if token.is_empty() || is_result_token(token) {
            continue;
        }
        if token == "--" || token == "Z0" {
            continue;
        }
        let san_text = token.replace('0', "O");
        let parsed = SanPlus::from_ascii(san_text.as_bytes())
            .map_err(|_| format!("unreadable move '{}' in PGN", raw))?;
        let mv = parsed
            .san
            .to_move(&start_pos)
            .map_err(|_| format!("illegal move '{}' in PGN", raw))?;
        let san = SanPlus::from_move(start_pos.clone(), mv).to_string();
        start_pos = start_pos
            .play(mv)
            .map_err(|_| format!("illegal move '{}' in PGN", raw))?;
        moves.push(PgnMove { san, mv });
    }

    Ok(PgnGame {
        headers,
        start,
        moves,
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

/// Serialise the current game timeline as a PGN. Headers from an imported
/// PGN are preserved; missing mandatory tags get defaults.
pub fn game_to_pgn(state: &GameState, headers: &[(String, String)]) -> String {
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
    let start_pos = state.start_fen();
    if start_pos != START_FEN {
        tags.push(("SetUp".to_owned(), "1".to_owned()));
        tags.push(("FEN".to_owned(), start_pos));
    }

    let mut out = String::new();
    for (key, value) in &tags {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("[{key} \"{escaped}\"]\n"));
    }
    out.push('\n');

    let result = tags
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Result"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("*");
    let mut line = String::new();
    let mut number = state.start_fullmove();
    let mut white = state.start_white_to_move();
    let push_token = |token: &str, out: &mut String, line: &mut String| {
        if !line.is_empty() && line.len() + 1 + token.len() > 78 {
            out.push_str(line.trim_end());
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(token);
    };

    let mut first_move = true;
    for record in state.move_list() {
        if white {
            push_token(&format!("{number}."), &mut out, &mut line);
        } else if first_move {
            push_token(&format!("{number}..."), &mut out, &mut line);
        }
        push_token(&record.san, &mut out, &mut line);
        first_move = false;
        if white {
            white = false;
        } else {
            white = true;
            number += 1;
        }
    }
    push_token(result, &mut out, &mut line);
    out.push_str(line.trim_end());
    out.push('\n');
    out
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
        assert!(pgn.contains("1... e5 2. Nf3 *"));
    }
}
