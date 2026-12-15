//! Minimal parser for the UCI messages the app cares about.

use crate::score::Score;

/// One `info` line that carries an evaluation and a principal variation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InfoUpdate {
    pub depth: Option<u32>,
    pub multipv: u32,
    pub score: Option<Score>,
    pub nodes: Option<u64>,
    pub nps: Option<u64>,
    pub time_ms: Option<u64>,
    /// Moves in UCI notation (`e2e4`, `e7e8q`, ...).
    pub pv: Vec<String>,
}

/// Parse a UCI `info ...` line. Returns `None` for lines that do not contain
/// both a score and a principal variation.
pub fn parse_info_line(line: &str) -> Option<InfoUpdate> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "info" {
        return None;
    }

    let mut info = InfoUpdate {
        multipv: 1,
        ..InfoUpdate::default()
    };
    let mut score: Option<Score> = None;

    while let Some(token) = tokens.next() {
        match token {
            "depth" => info.depth = tokens.next().and_then(|v| v.parse().ok()),
            "nodes" => info.nodes = tokens.next().and_then(|v| v.parse().ok()),
            "nps" => info.nps = tokens.next().and_then(|v| v.parse().ok()),
            "time" => info.time_ms = tokens.next().and_then(|v| v.parse().ok()),
            "multipv" => {
                info.multipv = tokens
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .filter(|v| *v >= 1)
                    .unwrap_or(1);
            }
            "score" => {
                let kind = tokens.next()?;
                let value = tokens.next().and_then(|v| v.parse::<i32>().ok())?;
                score = match kind {
                    "cp" => Some(Score::Cp(value)),
                    "mate" => Some(Score::Mate(value)),
                    _ => None,
                };
                // "lowerbound" / "upperbound" may follow, they are irrelevant here.
            }
            "pv" => {
                info.pv = tokens.map(str::to_owned).collect();
                break;
            }
            _ => {}
        }
    }

    if score.is_none() || info.pv.is_empty() {
        return None;
    }
    info.score = score;
    Some(info)
}

/// `bestmove e2e4 ponder e7e5` -> `Some("e2e4")`.
pub fn parse_bestmove(line: &str) -> Option<String> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "bestmove" {
        return None;
    }
    let mv = tokens.next()?;
    if mv == "(none)" {
        None
    } else {
        Some(mv.to_owned())
    }
}

/// `id name Stockfish 19` -> `Some("Stockfish 19")`.
pub fn parse_id_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("id name")?;
    let name = rest.trim();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_typical_info_line() {
        let line = "info depth 18 seldepth 24 multipv 2 score cp -45 nodes 123456 nps 1500000 \
                    hashfull 12 tbhits 0 time 82 pv d2d4 g8f6 c2c4 e7e6";
        let info = parse_info_line(line).expect("info line");
        assert_eq!(info.depth, Some(18));
        assert_eq!(info.multipv, 2);
        assert_eq!(info.score, Some(Score::Cp(-45)));
        assert_eq!(info.nodes, Some(123_456));
        assert_eq!(info.nps, Some(1_500_000));
        assert_eq!(info.time_ms, Some(82));
        assert_eq!(info.pv, vec!["d2d4", "g8f6", "c2c4", "e7e6"]);
    }

    #[test]
    fn multipv_defaults_to_one_and_handles_mate_and_bounds() {
        let line = "info depth 31 score mate -3 lowerbound nodes 999 pv a2a3 b7b5";
        let info = parse_info_line(line).unwrap();
        assert_eq!(info.multipv, 1);
        assert_eq!(info.score, Some(Score::Mate(-3)));
        assert_eq!(info.pv, vec!["a2a3", "b7b5"]);
    }

    #[test]
    fn ignores_incomplete_or_other_lines() {
        assert!(parse_info_line("info depth 12 nodes 100 nps 1000").is_none());
        assert!(parse_info_line("info score cp 12 pv e2e4").is_some());
        assert!(parse_info_line("bestmove e2e4").is_none());
        assert!(parse_info_line("info string NNUE loaded").is_none());
        assert!(parse_info_line("info depth 5 score cp").is_none());
    }

    #[test]
    fn parses_bestmove_and_engine_name() {
        assert_eq!(
            parse_bestmove("bestmove g1f3 ponder d7d5").as_deref(),
            Some("g1f3")
        );
        assert_eq!(parse_bestmove("bestmove (none)"), None);
        assert_eq!(parse_id_name("id name Stockfish 19"), Some("Stockfish 19"));
        assert_eq!(parse_id_name("id author the Stockfish developers"), None);
    }
}
