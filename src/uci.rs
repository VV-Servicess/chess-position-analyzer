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
    /// Tablebase probes reported by the engine (`tbhits`).
    pub tbhits: Option<u64>,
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
            "tbhits" => info.tbhits = tokens.next().and_then(|v| v.parse().ok()),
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

/// A UCI option advertised by the engine in an `option name ...` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UciOption {
    pub name: String,
    pub kind: String,
    pub default: Option<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub vars: Vec<String>,
}

/// Parse a UCI option declaration, e.g.
/// `option name Hash type spin default 16 min 1 max 33554432`.
pub fn parse_option_line(line: &str) -> Option<UciOption> {
    let rest = line.trim().strip_prefix("option")?.trim_start();
    let rest = rest
        .strip_prefix("name ")
        .or_else(|| rest.strip_prefix("name\t"))?
        .trim_start();
    let type_pos = rest.find(" type ")?;
    let name = rest[..type_pos].trim();
    if name.is_empty() {
        return None;
    }
    let mut tokens = rest[type_pos + 1..].split_whitespace();
    let mut option = UciOption {
        name: name.to_owned(),
        kind: String::new(),
        default: None,
        min: None,
        max: None,
        vars: Vec::new(),
    };
    let mut pending: Option<&str> = None;
    for token in tokens.by_ref() {
        if let Some(key) = pending.take() {
            match key {
                "type" => option.kind = token.to_ascii_lowercase(),
                "default" => option.default = Some(token.to_owned()),
                "min" => option.min = token.parse().ok(),
                "max" => option.max = token.parse().ok(),
                "var" => option.vars.push(token.to_owned()),
                _ => {}
            }
            continue;
        }
        match token {
            "type" | "default" | "min" | "max" | "var" => pending = Some(token),
            _ => {}
        }
    }
    if option.kind.is_empty() {
        return None;
    }
    Some(option)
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
        assert_eq!(info.tbhits, Some(0));
        assert_eq!(info.pv, vec!["d2d4", "g8f6", "c2c4", "e7e6"]);

        let tb =
            parse_info_line("info depth 40 tbhits 1234567 score cp 0 nodes 900 pv e4 e5").unwrap();
        assert_eq!(tb.tbhits, Some(1_234_567));
        let no_tb = parse_info_line("info depth 10 score cp 5 pv e2e4 e7e5").unwrap();
        assert_eq!(no_tb.tbhits, None);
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
    fn parses_engine_option_declarations() {
        let spin = parse_option_line("option name Hash type spin default 16 min 1 max 33554432")
            .expect("spin option");
        assert_eq!(spin.name, "Hash");
        assert_eq!(spin.kind, "spin");
        assert_eq!(spin.default.as_deref(), Some("16"));
        assert_eq!(spin.min, Some(1));
        assert_eq!(spin.max, Some(33_554_432));

        let combo = parse_option_line(
            "option name Style type combo default Normal var Solid var Normal var Risky",
        )
        .unwrap();
        assert_eq!(combo.name, "Style");
        assert_eq!(combo.kind, "combo");
        assert_eq!(combo.default.as_deref(), Some("Normal"));
        assert_eq!(combo.vars, ["Solid", "Normal", "Risky"]);

        let check = parse_option_line("option name Ponder type check default false").unwrap();
        assert_eq!(check.name, "Ponder");
        assert_eq!(check.kind, "check");
        assert_eq!(check.default.as_deref(), Some("false"));

        let button = parse_option_line("option name Clear Hash type button").unwrap();
        assert_eq!(button.kind, "button");
        assert_eq!(button.default, None);

        let text = parse_option_line("option name SyzygyPath type string default <empty>").unwrap();
        assert_eq!(text.name, "SyzygyPath");
        assert_eq!(text.default.as_deref(), Some("<empty>"));
    }

    #[test]
    fn rejects_bad_option_lines() {
        assert!(parse_option_line("option name Threads type").is_none());
        assert!(parse_option_line("option name type spin").is_none());
        assert!(parse_option_line("info depth 4 score cp 1 pv e2e4").is_none());
        assert!(parse_option_line("option type spin default 1").is_none());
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
