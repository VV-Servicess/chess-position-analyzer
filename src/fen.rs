//! Extract and normalise a FEN from text or a Lichess analysis URL.

use std::sync::OnceLock;

use regex::Regex;

use crate::position::{position_from_fen, position_to_fen};

fn fen_regex() -> &'static Regex {
    static FEN_RE: OnceLock<Regex> = OnceLock::new();
    FEN_RE.get_or_init(|| {
        Regex::new(
            r"((?:[rnbqkpRNBQKP1-8]+/){7}[rnbqkpRNBQKP1-8]+)(?:\s+([wb])(?:\s+(K?Q?k?q?|-)(?:\s+([a-h][1-8]|-)(?:\s+(\d+)\s+(\d+))?)?)?)?",
        )
        .expect("valid FEN regex")
    })
}

/// Extract, validate and normalise a FEN from arbitrary pasted text.
///
/// Accepts a plain FEN, a FEN surrounded by other text, or a Lichess analysis
/// URL such as `https://lichess.org/analysis/standard/<fen with underscores>`.
pub fn parse_fen(text: &str) -> Result<String, String> {
    let mut text = text.trim().to_owned();
    if text.is_empty() {
        return Err("Nothing to read.".to_owned());
    }

    // Lichess analysis URLs look like /analysis/<fen with underscores>.
    if text.contains("lichess.org/analysis") {
        if let Some((_, tail)) = text.split_once("/analysis") {
            let tail = tail
                .split(['?', '#'])
                .next()
                .unwrap_or("")
                .trim_matches('/');
            let tail = tail.strip_prefix("standard/").unwrap_or(tail);
            if !tail.is_empty() {
                text = tail.replace('_', " ");
            }
        }
    }

    let caps = fen_regex()
        .captures(&text)
        .ok_or_else(|| "No FEN found in that text.".to_owned())?;
    let placement = &caps[1];
    let turn = caps.get(2).map_or("w", |m| m.as_str());
    let castling = caps.get(3).map_or("-", |m| m.as_str());
    let ep = caps.get(4).map_or("-", |m| m.as_str());
    let half = caps.get(5).map_or("0", |m| m.as_str());
    let full = caps.get(6).map_or("1", |m| m.as_str());

    let fen = format!("{placement} {turn} {castling} {ep} {half} {full}");
    let pos = position_from_fen(&fen)?;
    Ok(position_to_fen(&pos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::START_FEN;

    #[test]
    fn plain_fen_round_trips() {
        assert_eq!(parse_fen(START_FEN).unwrap(), START_FEN);
    }

    #[test]
    fn fen_surrounded_by_text() {
        let text = "position after 1. e4, see \
                    rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1 \
                    for details";
        assert_eq!(
            parse_fen(text).unwrap(),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
    }

    #[test]
    fn placement_only_gets_default_fields() {
        assert_eq!(
            parse_fen("8/8/8/8/8/8/8/K6k").unwrap(),
            "8/8/8/8/8/8/8/K6k w - - 0 1"
        );
    }

    #[test]
    fn lichess_analysis_url() {
        let url = "https://lichess.org/analysis/standard/r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R_b_KQkq_-_3_3";
        assert_eq!(
            parse_fen(url).unwrap(),
            "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3"
        );
    }

    #[test]
    fn rejects_empty_garbage_and_illegal_positions() {
        assert_eq!(parse_fen("   ").unwrap_err(), "Nothing to read.");
        assert_eq!(
            parse_fen("no position here").unwrap_err(),
            "No FEN found in that text."
        );
        // syntactically FEN-shaped but no kings
        assert!(parse_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err());
    }
}
