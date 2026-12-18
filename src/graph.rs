//! Batch evaluation of every position in a game for the evaluation graph.
//!
//! A short-lived, separate engine process evaluates each ply to a fixed depth
//! so the interactive analysis engine is left untouched. Evaluation can be
//! cancelled and records the engine's best move at each position for the move
//! quality report.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use shakmaty::san::SanPlus;

use crate::engine::{EngineEvent, EngineHandle, ThinkLimit};
use crate::position::{move_from_uci, position_from_fen};
use crate::score::Score;

/// Default depth used for graph evaluation.
pub const DEFAULT_GRAPH_DEPTH: u32 = 12;

/// Maximum time one position may take during graph evaluation.
const PER_POSITION_TIMEOUT: Duration = Duration::from_secs(30);

/// Progress events from the graph evaluation thread.
#[derive(Debug, Clone)]
pub enum GraphEvent {
    Progress {
        done: usize,
        total: usize,
    },
    /// Evaluation of one ply, from the side to move's point of view, plus the
    /// engine's preferred move (SAN) at that position when available.
    Score {
        ply: usize,
        score: Score,
        best: Option<String>,
    },
    Done,
    /// The evaluation was stopped by the user or superseded.
    Cancelled,
    Failed(String),
}

/// Handle used to stop a running graph evaluation.
#[derive(Debug, Clone, Default)]
pub struct GraphCancel {
    flag: Arc<AtomicBool>,
}

impl GraphCancel {
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }
}

/// Evaluations collected for a whole game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphData {
    /// Side-to-move score for each ply `0..=total_plies`.
    pub scores: Vec<Option<Score>>,
    /// Whether White is to move at each ply.
    pub white_to_move: Vec<bool>,
    /// Engine best move (SAN) found at each ply, when reported.
    pub best_moves: Vec<Option<String>>,
    pub complete: bool,
    /// Depth used for this evaluation.
    pub depth: u32,
}

impl GraphData {
    pub fn new(white_to_move: Vec<bool>) -> Self {
        Self::with_depth(white_to_move, DEFAULT_GRAPH_DEPTH)
    }

    pub fn with_depth(white_to_move: Vec<bool>, depth: u32) -> Self {
        let len = white_to_move.len();
        Self {
            scores: vec![None; len],
            white_to_move,
            best_moves: vec![None; len],
            complete: false,
            depth,
        }
    }

    /// Evaluation at `ply` from White's point of view.
    pub fn white_score(&self, ply: usize) -> Option<Score> {
        let score = (*self.scores.get(ply)?)?;
        let white_to_move = *self.white_to_move.get(ply)?;
        Some(score.white_pov(white_to_move))
    }

    /// Number of plies covered by the graph (moves in the evaluated line).
    pub fn total_plies(&self) -> usize {
        self.scores.len().saturating_sub(1)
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
    spawn_game_evaluation_cancellable(engine_path, fens, threads, hash_mb, depth).0
}

/// Like [`spawn_game_evaluation`], also returning a [`GraphCancel`] handle.
pub fn spawn_game_evaluation_cancellable(
    engine_path: &Path,
    fens: Vec<String>,
    threads: u32,
    hash_mb: u32,
    depth: u32,
) -> (Receiver<GraphEvent>, GraphCancel) {
    let (tx, rx) = mpsc::channel();
    let cancel = GraphCancel::default();
    let cancel_flag = Arc::clone(&cancel.flag);
    let engine_path = engine_path.to_path_buf();
    let depth = depth.max(1);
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

        let finish_cancelled = |handle: &mut EngineHandle, tx: &mpsc::Sender<GraphEvent>| {
            handle.shutdown();
            let _ = tx.send(GraphEvent::Cancelled);
        };

        for (ply, fen) in fens.into_iter().enumerate() {
            if cancel_flag.load(Ordering::Relaxed) {
                finish_cancelled(&mut handle, &tx);
                return;
            }
            let gen = ply as u64 + 1;
            handle.analyze(gen, fen.clone(), ThinkLimit::Depth(depth));
            let deadline = Instant::now() + PER_POSITION_TIMEOUT;
            let mut best: Option<Score> = None;
            let mut best_uci: Option<String> = None;
            let finished;
            loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    finish_cancelled(&mut handle, &tx);
                    return;
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    finished = false;
                    break;
                }
                match engine_rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
                    Ok(EngineEvent::Info { gen: g, info }) if g == gen => {
                        if info.multipv <= 1 {
                            if let Some(first) = info.pv.first() {
                                best_uci = Some(first.clone());
                            }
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
            if cancel_flag.load(Ordering::Relaxed) {
                finish_cancelled(&mut handle, &tx);
                return;
            }
            if let Some(score) = best {
                let best_san = best_uci.and_then(|uci| {
                    let pos = position_from_fen(&fen).ok()?;
                    let mv = move_from_uci(&pos, &uci)?;
                    Some(SanPlus::from_move(pos, mv).to_string())
                });
                if tx
                    .send(GraphEvent::Score {
                        ply,
                        score,
                        best: best_san,
                    })
                    .is_err()
                {
                    handle.shutdown();
                    return;
                }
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
    (rx, cancel)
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
        assert_eq!(data.depth, DEFAULT_GRAPH_DEPTH);
        assert_eq!(data.total_plies(), 2);
        data.scores[0] = Some(Score::Cp(20));
        data.scores[1] = Some(Score::Cp(-40));
        data.scores[2] = Some(Score::Mate(2));
        assert_eq!(data.white_score(0), Some(Score::Cp(20)));
        assert_eq!(data.white_score(1), Some(Score::Cp(40)));
        assert_eq!(data.white_score(2), Some(Score::Mate(2)));
        assert_eq!(data.white_score(3), None);
        let custom = GraphData::with_depth(vec![true; 4], 18);
        assert_eq!(custom.depth, 18);
        assert_eq!(custom.best_moves.len(), 4);
        assert!(custom.best_moves.iter().all(Option::is_none));
    }

    #[test]
    fn graph_cancel_handle_is_shared() {
        let cancel = GraphCancel::default();
        let clone = cancel.clone();
        assert!(!cancel.is_cancelled());
        clone.cancel();
        assert!(cancel.is_cancelled());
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
