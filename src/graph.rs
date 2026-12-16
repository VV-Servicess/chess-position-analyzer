//! Batch evaluation of every position in a game for the evaluation graph.
//!
//! A short-lived, separate engine process evaluates each ply to a fixed depth
//! so the interactive analysis engine is left untouched.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use crate::engine::{EngineEvent, EngineHandle, ThinkLimit};
use crate::score::Score;

/// Maximum time one position may take during graph evaluation.
const PER_POSITION_TIMEOUT: Duration = Duration::from_secs(30);

/// Progress events from the graph evaluation thread.
#[derive(Debug, Clone)]
pub enum GraphEvent {
    Progress {
        done: usize,
        total: usize,
    },
    /// Evaluation of one ply, from the side to move's point of view.
    Score {
        ply: usize,
        score: Score,
    },
    Done,
    Failed(String),
}

/// Evaluations collected for a whole game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphData {
    /// Side-to-move score for each ply `0..=total_plies`.
    pub scores: Vec<Option<Score>>,
    /// Whether White is to move at each ply.
    pub white_to_move: Vec<bool>,
    pub complete: bool,
}

impl GraphData {
    pub fn new(white_to_move: Vec<bool>) -> Self {
        Self {
            scores: vec![None; white_to_move.len()],
            white_to_move,
            complete: false,
        }
    }

    /// Evaluation at `ply` from White's point of view.
    pub fn white_score(&self, ply: usize) -> Option<Score> {
        let score = (*self.scores.get(ply)?)?;
        let white_to_move = *self.white_to_move.get(ply)?;
        Some(score.white_pov(white_to_move))
    }
}

/// Start evaluating `fens` in order on a background thread.
pub fn spawn_game_evaluation(
    engine_path: &Path,
    fens: Vec<String>,
    threads: u32,
    hash_mb: u32,
    depth: u32,
) -> Receiver<GraphEvent> {
    let (tx, rx) = mpsc::channel();
    let engine_path = engine_path.to_path_buf();
    thread::spawn(move || {
        let total = fens.len();
        let hash = hash_mb.clamp(16, 256);
        let (mut handle, engine_rx) =
            match EngineHandle::spawn(&engine_path, threads.max(1), hash, 1) {
                Ok(pair) => pair,
                Err(message) => {
                    let _ = tx.send(GraphEvent::Failed(message));
                    return;
                }
            };

        for (ply, fen) in fens.into_iter().enumerate() {
            let gen = ply as u64 + 1;
            handle.analyze(gen, fen, ThinkLimit::Depth(depth.max(1)));
            let deadline = Instant::now() + PER_POSITION_TIMEOUT;
            let mut best: Option<Score> = None;
            let finished;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    finished = false;
                    break;
                }
                match engine_rx.recv_timeout(remaining.min(Duration::from_millis(250))) {
                    Ok(EngineEvent::Info { gen: g, info }) if g == gen => {
                        if info.multipv <= 1 {
                            if let Some(score) = info.score {
                                best = Some(score);
                            }
                        }
                    }
                    Ok(EngineEvent::SearchFinished { gen: g }) if g == gen => {
                        finished = true;
                        break;
                    }
                    Ok(EngineEvent::Exited { message, .. }) => {
                        let _ = tx.send(GraphEvent::Failed(format!(
                            "Engine stopped during evaluation ({message})."
                        )));
                        handle.shutdown();
                        return;
                    }
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        let _ = tx.send(GraphEvent::Failed("Evaluation was cancelled.".to_owned()));
                        return;
                    }
                }
            }
            if !finished {
                let _ = tx.send(GraphEvent::Failed(format!(
                    "Evaluation timed out after move {ply}."
                )));
                handle.shutdown();
                return;
            }
            if let Some(score) = best {
                let _ = tx.send(GraphEvent::Score { ply, score });
            }
            if tx
                .send(GraphEvent::Progress {
                    done: ply + 1,
                    total,
                })
                .is_err()
            {
                handle.shutdown();
                return;
            }
        }
        handle.shutdown();
        let _ = tx.send(GraphEvent::Done);
    });
    rx
}

/// White-perspective evaluation normalised to `-1.0..=1.0` for plotting.
pub fn evaluation_value(score: Score) -> f32 {
    let cp = match score {
        Score::Cp(cp) => cp as f32,
        Score::Mate(n) if n > 0 => 1000.0,
        Score::Mate(_) => -1000.0,
    };
    (cp / 600.0).clamp(-1.0, 1.0)
}

/// Nearest ply index for a horizontal coordinate inside the graph.
pub fn ply_at_x(x: f32, left: f32, width: f32, total_plies: usize) -> usize {
    if total_plies == 0 || width <= 0.0 {
        return 0;
    }
    let t = ((x - left) / width).clamp(0.0, 1.0);
    (t * total_plies as f32).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluation_value_is_clamped_and_mate_aware() {
        assert_eq!(evaluation_value(Score::Cp(0)), 0.0);
        assert!((evaluation_value(Score::Cp(300)) - 0.5).abs() < 1e-6);
        assert!((evaluation_value(Score::Cp(-300)) + 0.5).abs() < 1e-6);
        assert_eq!(evaluation_value(Score::Cp(5000)), 1.0);
        assert_eq!(evaluation_value(Score::Cp(-5000)), -1.0);
        assert_eq!(evaluation_value(Score::Mate(3)), 1.0);
        assert_eq!(evaluation_value(Score::Mate(-2)), -1.0);
    }

    #[test]
    fn graph_data_converts_to_white_perspective() {
        let mut data = GraphData::new(vec![true, false, true]);
        data.scores[0] = Some(Score::Cp(20));
        data.scores[1] = Some(Score::Cp(-40));
        data.scores[2] = Some(Score::Mate(2));
        assert_eq!(data.white_score(0), Some(Score::Cp(20)));
        assert_eq!(data.white_score(1), Some(Score::Cp(40)));
        assert_eq!(data.white_score(2), Some(Score::Mate(2)));
        assert_eq!(data.white_score(3), None);
    }

    #[test]
    fn ply_at_x_rounds_to_nearest_ply() {
        assert_eq!(ply_at_x(0.0, 0.0, 100.0, 10), 0);
        assert_eq!(ply_at_x(100.0, 0.0, 100.0, 10), 10);
        assert_eq!(ply_at_x(44.0, 0.0, 100.0, 10), 4);
        assert_eq!(ply_at_x(46.0, 0.0, 100.0, 10), 5);
        assert_eq!(ply_at_x(-20.0, 0.0, 100.0, 10), 0);
        assert_eq!(ply_at_x(200.0, 0.0, 100.0, 10), 10);
        assert_eq!(ply_at_x(50.0, 0.0, 100.0, 0), 0);
        assert_eq!(ply_at_x(50.0, 0.0, 0.0, 10), 0);
    }
}
