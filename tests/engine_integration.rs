//! Integration tests against a real Stockfish binary, if one is installed.
//! They return early (effectively skipped) when no engine is found.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use chess_position_analyzer::bootstrap::{install_latest_stockfish, BootstrapEvent};
use chess_position_analyzer::discovery::{discover_engines, managed_engine_path};
use chess_position_analyzer::engine::{EngineEvent, EngineHandle, ThinkLimit};
use chess_position_analyzer::position::{position_from_fen, variation_san, START_FEN};

fn real_engine() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("STOCKFISH_PATH") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    discover_engines(None)
        .0
        .into_iter()
        .map(|engine| engine.path)
        .next()
}

#[test]
fn analyses_start_position_with_three_lines() {
    let Some(path) = real_engine() else {
        eprintln!("skipping: Stockfish is not installed");
        return;
    };

    let (mut handle, rx) = EngineHandle::spawn(&path, 1, 16, 3).expect("spawn engine");
    handle.analyze(1, START_FEN.to_owned(), ThinkLimit::Time(0.6));

    let deadline = Instant::now() + Duration::from_secs(25);
    let mut lines = BTreeMap::new();
    let mut saw_name = false;
    let mut finished = false;
    let mut exited = None;

    while Instant::now() < deadline && !finished {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(EngineEvent::Name(name)) => {
                assert!(
                    name.to_ascii_lowercase().contains("stockfish"),
                    "name: {name}"
                );
                saw_name = true;
            }
            Ok(EngineEvent::Info { gen: 1, info }) => {
                lines.insert(info.multipv, info);
            }
            Ok(EngineEvent::SearchFinished { gen: 1 }) => finished = true,
            Ok(EngineEvent::Exited { message, .. }) => {
                exited = Some(message);
                break;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    handle.shutdown();

    assert_eq!(exited, None, "engine exited early");
    assert!(saw_name, "engine did not identify itself");
    assert!(finished, "search did not finish within the timeout");

    for multipv in 1..=3 {
        let info = lines
            .get(&multipv)
            .unwrap_or_else(|| panic!("missing MultiPV line {multipv}"));
        assert!(info.depth.unwrap_or(0) >= 1);
        assert!(info.nodes.unwrap_or(0) > 0);
        assert!(info.score.is_some());
        assert!(!info.pv.is_empty());
    }

    let first = &lines[&1];
    let pos = position_from_fen(START_FEN).unwrap();
    let san = variation_san(&pos, &first.pv, 14);
    assert!(!san.is_empty());
    assert!(first.pv[0].len() >= 4, "uci move: {}", first.pv[0]);
    assert!(san.split_whitespace().count() >= 1);
}

#[test]
fn new_request_interrupts_a_running_search() {
    let Some(path) = real_engine() else {
        eprintln!("skipping: Stockfish is not installed");
        return;
    };

    let (mut handle, rx) = EngineHandle::spawn(&path, 1, 16, 1).expect("spawn engine");
    handle.analyze(1, START_FEN.to_owned(), ThinkLimit::Time(10.0));

    // Wait until the long search is definitely producing output.
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut searching = false;
    while Instant::now() < deadline && !searching {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(EngineEvent::Info { gen: 1, .. }) => searching = true,
            Ok(EngineEvent::Exited { message, .. }) => panic!("engine exited: {message}"),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(searching, "engine never started searching");

    let started = Instant::now();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    handle.analyze(2, after_e4.to_owned(), ThinkLimit::Time(0.2));

    let mut got_info = false;
    let mut finished = false;
    let deadline = started + Duration::from_secs(15);
    while Instant::now() < deadline && !finished {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(EngineEvent::Info { gen: 2, .. }) => got_info = true,
            Ok(EngineEvent::SearchFinished { gen: 2 }) => finished = true,
            Ok(EngineEvent::Exited { message, .. }) => panic!("engine exited: {message}"),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let elapsed = started.elapsed();
    handle.shutdown();

    assert!(
        got_info && finished,
        "second search did not complete (info={got_info}, finished={finished})"
    );
    assert!(
        elapsed < Duration::from_secs(6),
        "interrupt took {elapsed:?}; the 10 s search was not interrupted"
    );
}

/// Manual end-to-end check of the automatic installer. Downloads ~78 MB from
/// GitHub and installs into the app's data folder, so it is ignored by default.
#[test]
#[ignore = "downloads Stockfish from GitHub and installs it"]
fn downloads_and_installs_latest_stockfish() {
    let last_stage = std::cell::RefCell::new(String::new());
    let last_mb = std::cell::Cell::new(0u64);
    let path = install_latest_stockfish(&|event| match event {
        BootstrapEvent::Stage(stage) => {
            println!("stage: {stage}");
            *last_stage.borrow_mut() = stage;
        }
        BootstrapEvent::Download { downloaded, total } => {
            let mb = downloaded / (4 * 1024 * 1024);
            if mb != last_mb.get() {
                last_mb.set(mb);
                println!(
                    "downloaded {} MB of {:?} ({})",
                    downloaded / (1024 * 1024),
                    total.map(|t| t / (1024 * 1024)),
                    last_stage.borrow()
                );
            }
        }
        BootstrapEvent::Extracting => println!("extracting..."),
        _ => {}
    })
    .expect("installer failed");

    assert!(
        path.is_file(),
        "installed engine missing: {}",
        path.display()
    );
    assert_eq!(Some(path.clone()), managed_engine_path());

    let (mut handle, rx) = EngineHandle::spawn(&path, 1, 16, 1).expect("start installed engine");
    handle.analyze(1, START_FEN.to_owned(), ThinkLimit::Time(0.3));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut done = false;
    while Instant::now() < deadline && !done {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(EngineEvent::SearchFinished { gen: 1 }) => done = true,
            Ok(EngineEvent::Exited { message, .. }) => panic!("engine exited: {message}"),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    handle.shutdown();
    assert!(done, "installed engine did not complete a search");
}
