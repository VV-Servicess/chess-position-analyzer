//! Engine scores and evaluation helpers.
//!
//! UCI reports scores from the point of view of the side to move. The UI shows
//! everything from White's point of view, so the helpers here convert with
//! [`Score::white_pov`].

use serde::{Deserialize, Serialize};

/// A score as reported by a UCI engine (side-to-move point of view).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Score {
    /// Evaluation in centipawns.
    Cp(i32),
    /// Mate in `n` moves (negative when the side to move is being mated).
    Mate(i32),
}

impl Score {
    /// Convert to White's point of view.
    pub fn white_pov(self, white_to_move: bool) -> Score {
        if white_to_move {
            self
        } else {
            match self {
                Score::Cp(cp) => Score::Cp(-cp),
                Score::Mate(n) => Score::Mate(-n),
            }
        }
    }

    /// White's expected share of the result, in `0.0..=1.0`, for the eval bar.
    pub fn white_share(self, white_to_move: bool) -> f32 {
        match self.white_pov(white_to_move) {
            Score::Mate(n) => {
                if n > 0 {
                    1.0
                } else {
                    0.0
                }
            }
            Score::Cp(cp) => {
                let cp = cp.clamp(-1500, 1500) as f32;
                1.0 / (1.0 + (-cp / 320.0).exp())
            }
        }
    }

    /// Short display string, e.g. `+0.31`, `-1.20`, `#4` or `-#2`.
    pub fn format_white(self, white_to_move: bool) -> String {
        match self.white_pov(white_to_move) {
            Score::Cp(cp) => format!("{:+.2}", cp as f64 / 100.0),
            Score::Mate(n) if n > 0 => format!("#{n}"),
            Score::Mate(n) => format!("-#{}", n.unsigned_abs()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp_formatting_is_white_pov() {
        assert_eq!(Score::Cp(31).format_white(true), "+0.31");
        assert_eq!(Score::Cp(31).format_white(false), "-0.31");
        assert_eq!(Score::Cp(-250).format_white(false), "+2.50");
        assert_eq!(Score::Cp(0).format_white(true), "+0.00");
    }

    #[test]
    fn mate_formatting_is_white_pov() {
        assert_eq!(Score::Mate(4).format_white(true), "#4");
        assert_eq!(Score::Mate(4).format_white(false), "-#4");
        assert_eq!(Score::Mate(-2).format_white(false), "#2");
    }

    #[test]
    fn white_share_is_symmetric_and_bounded() {
        assert!((Score::Cp(0).white_share(true) - 0.5).abs() < 1e-6);
        let s = Score::Cp(100).white_share(true);
        assert!(s > 0.5 && s < 1.0);
        let mirrored = Score::Cp(100).white_share(false);
        assert!((s + mirrored - 1.0).abs() < 1e-6);
        assert_eq!(Score::Mate(3).white_share(true), 1.0);
        assert_eq!(Score::Mate(-3).white_share(true), 0.0);
        assert_eq!(Score::Mate(3).white_share(false), 0.0);
        assert!(Score::Cp(100_000).white_share(true) < 1.0);
        assert!(Score::Cp(-100_000).white_share(true) > 0.0);
    }
}
