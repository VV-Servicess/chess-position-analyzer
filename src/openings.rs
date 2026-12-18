//! Local ECO opening names.
//!
//! A compact, embedded table maps UCI move prefixes from the standard start
//! position to an ECO code and opening name. Lookup uses the longest matching
//! prefix, so transpositions into a known line win over broad parent entries.
//! No network access is needed for opening names.

/// A matched opening line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    pub eco: &'static str,
    pub name: &'static str,
    /// Number of plies in the matched prefix.
    pub plies: usize,
}

impl Opening {
    /// Short label such as `C60 Ruy Lopez`.
    pub fn label(&self) -> String {
        format!("{} {}", self.eco, self.name)
    }
}

struct OpeningEntry {
    moves: &'static str,
    eco: &'static str,
    name: &'static str,
}

const fn entry(moves: &'static str, eco: &'static str, name: &'static str) -> OpeningEntry {
    OpeningEntry { moves, eco, name }
}

/// Embedded opening book, keyed by UCI moves from the standard start.
#[rustfmt::skip]
const OPENINGS: &[OpeningEntry] = &[
    // A00-A99: flank and irregular openings, English, Dutch, Benoni, etc.
    entry("b2b4", "A00", "Polish (Sokolsky) Opening"),
    entry("g2g4", "A00", "Grob Opening"),
    entry("b1a3", "A00", "Durkin Opening"),
    entry("b1c3", "A00", "Van Geet Opening"),
    entry("b2b3", "A01", "Nimzo-Larsen Attack"),
    entry("f2f4", "A02", "Bird's Opening"),
    entry("g1f3", "A04", "Réti Opening"),
    entry("c2c4", "A10", "English Opening"),
    entry("c2c4 e7e5", "A20", "English Opening, King's English"),
    entry("c2c4 g8f6", "A15", "English Opening, Anglo-Indian"),
    entry("c2c4 c7c5", "A30", "English Opening, Symmetrical"),
    entry("c2c4 e7e6", "A13", "English Opening, Agincourt"),
    entry("d2d4", "A40", "Queen's Pawn Game"),
    entry("d2d4 g8f6", "A45", "Indian Game"),
    entry("d2d4 g8f6 c1g5", "A45", "Trompowsky Attack"),
    entry("d2d4 g8f6 g1f3", "A46", "Indian Game, Knights"),
    entry("d2d4 c7c5", "A43", "Old Benoni Defence"),
    entry("d2d4 f7f5", "A80", "Dutch Defence"),
    entry("d2d4 f7f5 g2g3", "A81", "Dutch Defence, Fianchetto"),
    entry("d2d4 f7f5 c2c4", "A84", "Dutch Defence, 2.c4"),
    entry("d2d4 f7f5 g1f3", "A85", "Dutch Defence, 2.Nf3"),
    entry("d2d4 f7f5 g1f3 g8f6", "A85", "Dutch Defence, Queen's Knight"),
    entry("d2d4 e7e6", "A40", "Queen's Pawn Game, Horwitz"),
    entry("d2d4 d7d6", "A41", "Queen's Pawn Game, Wade"),
    entry("d2d4 g7g6", "A40", "Queen's Pawn Game, Modern"),
    entry("e2e4 c7c5", "B20", "Sicilian Defence"),

    // B00-B99: semi-open games, mostly Sicilian.
    entry("e2e4", "B00", "King's Pawn Game"),
    entry("e2e4 b8c6", "B00", "Nimzowitsch Defence"),
    entry("e2e4 b7b6", "B00", "Owen Defence"),
    entry("e2e4 d7d5", "B01", "Scandinavian Defence"),
    entry("e2e4 d7d5 e4d5 d8d5", "B01", "Scandinavian Defence, Mieses"),
    entry("e2e4 g8f6", "B02", "Alekhine Defence"),
    entry("e2e4 g7g6", "B06", "Modern Defence"),
    entry("e2e4 d7d6", "B07", "Pirc Defence"),
    entry("e2e4 d7d6 d2d4 g8f6 b1c3 g7g6 g1f3", "B08", "Pirc Defence, Classical"),
    entry("e2e4 c7c6", "B10", "Caro-Kann Defence"),
    entry("e2e4 c7c6 d2d4 d7d5 e4e5", "B12", "Caro-Kann Defence, Advance"),
    entry("e2e4 c7c6 d2d4 d7d5 e4d5 c6d5", "B13", "Caro-Kann Defence, Exchange"),
    entry("e2e4 c7c5 d2d4 c5d4 c2c3", "B21", "Sicilian Defence, Smith-Morra Gambit"),
    entry("e2e4 c7c5 d2d4 c5d4 c2c3 d4c3 b1c3", "B21", "Sicilian Defence, Smith-Morra Accepted"),
    entry("e2e4 c7c5 c2c3", "B22", "Sicilian Defence, Alapin"),
    entry("e2e4 c7c5 b1c3", "B23", "Sicilian Defence, Closed"),
    entry("e2e4 c7c5 g1f3", "B27", "Sicilian Defence, 2.Nf3"),
    entry("e2e4 c7c5 g1f3 b8c6", "B30", "Sicilian Defence, Old Sicilian"),
    entry("e2e4 c7c5 g1f3 e7e6", "B40", "Sicilian Defence, 2...e6"),
    entry("e2e4 c7c5 g1f3 d7d6 d2d4", "B50", "Sicilian Defence, Open"),
    entry("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4", "B54", "Sicilian Defence, Open"),
    entry("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 g7g6", "B70", "Sicilian Defence, Dragon"),
    entry("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6", "B90", "Sicilian Defence, Najdorf"),

    // C00-C99: French, open games and the Ruy Lopez.
    entry("e2e4 e7e6", "C00", "French Defence"),
    entry("e2e4 e7e6 d2d4 d7d5 e4d5 e6d5", "C01", "French Defence, Exchange"),
    entry("e2e4 e7e6 d2d4 d7d5 e4e5", "C02", "French Defence, Advance"),
    entry("e2e4 e7e6 d2d4 d7d5 b1d2", "C03", "French Defence, Tarrasch"),
    entry("e2e4 e7e6 d2d4 d7d5 b1c3", "C10", "French Defence, Paulsen"),
    entry("e2e4 e7e6 d2d4 d7d5 b1c3 f8b4", "C15", "French Defence, Winawer"),
    entry("e2e4 e7e5", "C20", "King's Pawn Game"),
    entry("e2e4 e7e5 d2d4 e5d4", "C21", "Centre Game"),
    entry("e2e4 e7e5 f1c4", "C23", "Bishop's Opening"),
    entry("e2e4 e7e5 b1c3", "C25", "Vienna Game"),
    entry("e2e4 e7e5 f2f4", "C30", "King's Gambit"),
    entry("e2e4 e7e5 f2f4 e5f4", "C33", "King's Gambit Accepted"),
    entry("e2e4 e7e5 g1f3", "C40", "King's Knight Opening"),
    entry("e2e4 e7e5 g1f3 d7d6", "C41", "Philidor Defence"),
    entry("e2e4 e7e5 g1f3 g8f6", "C42", "Petrov Defence"),
    entry("e2e4 e7e5 g1f3 b8c6", "C44", "King's Pawn Game"),
    entry("e2e4 e7e5 g1f3 b8c6 d2d4", "C45", "Scotch Game"),
    entry("e2e4 e7e5 g1f3 b8c6 f1c4", "C50", "Italian Game"),
    entry("e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 b2b4", "C51", "Evans Gambit"),
    entry("e2e4 e7e5 g1f3 b8c6 f1c4 g8f6", "C55", "Two Knights Defence"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5", "C60", "Ruy Lopez"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5 g8f6", "C65", "Ruy Lopez, Berlin Defence"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5c6", "C68", "Ruy Lopez, Exchange"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4", "C70", "Ruy Lopez, Morphy Defence"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1", "C84", "Ruy Lopez, Closed"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1 f8e7", "C88", "Ruy Lopez, Closed"),
    entry("e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1 f8e7 f1e1 b7b5", "C89", "Ruy Lopez, Marshall Attack"),

    // D00-D99: closed games and the Grünfeld.
    entry("d2d4 d7d5", "D00", "Queen's Pawn Game"),
    entry("d2d4 d7d5 c1f4", "D00", "London System"),
    entry("d2d4 d7d5 b1c3 g8f6 c1g5", "D01", "Richter-Veresov Attack"),
    entry("d2d4 d7d5 g1f3", "D02", "Queen's Pawn Game, 2.Nf3"),
    entry("d2d4 d7d5 g1f3 g8f6 e2e3", "D04", "Colle System"),
    entry("d2d4 d7d5 c2c4", "D06", "Queen's Gambit"),
    entry("d2d4 d7d5 c2c4 b8c6", "D07", "Queen's Gambit Declined, Chigorin"),
    entry("d2d4 d7d5 c2c4 e7e5", "D08", "Queen's Gambit Declined, Albin Countergambit"),
    entry("d2d4 d7d5 c2c4 c7c6", "D10", "Slav Defence"),
    entry("d2d4 d7d5 c2c4 c7c6 g1f3", "D11", "Slav Defence, 3.Nf3"),
    entry("d2d4 d7d5 c2c4 c7c6 g1f3 g8f6 b1c3 d5c4", "D16", "Slav Defence, 4...dxc4"),
    entry("d2d4 d7d5 c2c4 d5c4", "D20", "Queen's Gambit Accepted"),
    entry("d2d4 d7d5 c2c4 e7e6", "D30", "Queen's Gambit Declined"),
    entry("d2d4 d7d5 c2c4 e7e6 b1c3", "D31", "Queen's Gambit Declined, 3.Nc3"),
    entry("d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 c4d5 e6d5", "D35", "Queen's Gambit Declined, Exchange"),
    entry("d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 g1f3", "D37", "Queen's Gambit Declined, 4.Nf3"),
    entry("d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 g1f3 c7c6", "D43", "Semi-Slav Defence"),
    entry("d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 g1f3 c7c6 e2e3", "D45", "Semi-Slav Defence, 5.e3"),
    entry("d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 c1g5", "D50", "Queen's Gambit Declined, 4.Bg5"),
    entry("d2d4 g8f6 c2c4 g7g6 g2g3", "D70", "Neo-Grünfeld Defence"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 d7d5", "D80", "Grünfeld Defence"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 d7d5 c4d5 f6d5", "D85", "Grünfeld Defence, Exchange"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 d7d5 g1f3", "D90", "Grünfeld Defence, Three Knights"),

    // E00-E99: Indian defences.
    entry("d2d4 g8f6 c2c4 e7e6", "E00", "Indian Game, East Indian Defence"),
    entry("d2d4 g8f6 c2c4 e7e6 g2g3 d7d5 f1g2", "E01", "Catalan Opening"),
    entry("d2d4 g8f6 c2c4 e7e6 g1f3 b7b6", "E12", "Queen's Indian Defence"),
    entry("d2d4 g8f6 c2c4 e7e6 b1c3 f8b4", "E20", "Nimzo-Indian Defence"),
    entry("d2d4 g8f6 c2c4 e7e6 b1c3 f8b4 g1f3", "E21", "Nimzo-Indian Defence, Three Knights"),
    entry("d2d4 g8f6 c2c4 e7e6 b1c3 f8b4 d1c2", "E32", "Nimzo-Indian Defence, Classical"),
    entry("d2d4 g8f6 c2c4 e7e6 b1c3 f8b4 e2e3", "E40", "Nimzo-Indian Defence, Rubinstein"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 f8g7 g2g3", "E60", "King's Indian Defence, 4.g3"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 f8g7 e2e4", "E70", "King's Indian Defence, 4.e4"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 f8g7 e2e4 d7d6 g1f3", "E90", "King's Indian Defence, 5.Nf3"),
    entry("d2d4 g8f6 c2c4 g7g6 b1c3 f8g7 e2e4 d7d6 g1f3 e8g8 f1e2", "E91", "King's Indian Defence, 6.Be2"),
];

/// Number of embedded opening lines (useful for diagnostics and tests).
pub fn entry_count() -> usize {
    OPENINGS.len()
}

fn matches(entry_moves: &str, moves: &[&str]) -> Option<usize> {
    let key: Vec<&str> = entry_moves.split_whitespace().collect();
    if key.len() > moves.len() {
        return None;
    }
    if key.iter().zip(moves.iter()).all(|(want, got)| want == got) {
        Some(key.len())
    } else {
        None
    }
}

/// Look up the deepest known opening for a UCI move list.
pub fn lookup_uci_strs(moves: &[&str]) -> Option<Opening> {
    OPENINGS
        .iter()
        .filter_map(|entry| {
            let plies = matches(entry.moves, moves)?;
            Some(Opening {
                eco: entry.eco,
                name: entry.name,
                plies,
            })
        })
        .max_by_key(|opening| opening.plies)
}

/// Look up the deepest known opening for owned UCI move strings.
pub fn lookup_uci(moves: &[String]) -> Option<Opening> {
    let refs: Vec<&str> = moves.iter().map(String::as_str).collect();
    lookup_uci_strs(&refs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::{GameState, START_FEN};

    fn opening(prefix: &str) -> Option<Opening> {
        let moves: Vec<&str> = prefix.split_whitespace().collect();
        lookup_uci_strs(&moves)
    }

    #[test]
    fn finds_longest_matching_opening() {
        assert_eq!(
            opening("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6"),
            Some(Opening {
                eco: "B90",
                name: "Sicilian Defence, Najdorf",
                plies: 10
            })
        );
        // A longer, still-unknown continuation keeps the deepest known name.
        assert_eq!(
            opening("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6 e1g1"),
            opening("e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6")
        );
        // Shorter prefixes fall back to the broader parent entry.
        assert_eq!(opening("e2e4 e7e5").unwrap().eco, "C20");
        assert_eq!(opening("e2e4 c7c5").unwrap().eco, "B20");
        assert_eq!(opening("e2e4").unwrap().eco, "B00");
        assert_eq!(opening("d2d4 d7d5 c2c4").unwrap().eco, "D06");
        assert_eq!(opening("d2d4 d7d5 c2c4 c7c6 g1f3").unwrap().eco, "D11");
        // Unknown move sequences and a non-start position have no name.
        assert_eq!(opening(""), None);
        assert_eq!(opening("a2a3"), None);
        assert_eq!(
            lookup_uci(&["e2e4".to_owned(), "e7e5".to_owned()])
                .unwrap()
                .eco,
            "C20"
        );
    }

    #[test]
    fn every_embedded_line_is_legal_from_the_standard_start() {
        let state = GameState::new_game(false);
        assert_eq!(state.start_fen(), START_FEN);
        for entry in OPENINGS {
            let mut state = GameState::new_game(false);
            for token in entry.moves.split_whitespace() {
                assert!(
                    state.play_input(token),
                    "illegal move {token} in entry {} ({})",
                    entry.eco,
                    entry.name
                );
            }
            let uci: Vec<String> = entry.moves.split_whitespace().map(str::to_owned).collect();
            let found = lookup_uci(&uci).expect("entry resolves");
            assert_eq!(found.eco, entry.eco, "{}", entry.name);
            assert_eq!(found.name, entry.name);
            assert_eq!(found.plies, uci.len());
        }
    }

    #[test]
    fn labels_include_code_and_name() {
        let found = opening("c2c4").unwrap();
        assert_eq!(found.label(), "A10 English Opening");
        assert!(entry_count() > 80);
    }
}
