//! Background UCI engine process: one reader thread, one writer thread, and a
//! small command channel. New analysis requests and option changes interrupt
//! the current search so the engine is idle when they arrive.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::uci::{parse_id_name, parse_info_line, parse_option_line, InfoUpdate, UciOption};

/// Thinking-time presets shown in the UI.
pub const LIMIT_CHOICES: [&str; 8] = [
    "1.0 s", "2.0 s", "3.0 s", "5.0 s", "10.0 s", "Depth 18", "Depth 22", "Depth 26",
];
pub const DEFAULT_LIMIT_CHOICE: &str = "2.0 s";
/// Default number of principal variations shown.
pub const DEFAULT_MULTIPV: u32 = 3;
/// Largest MultiPV value offered in the settings dialog.
pub const MAX_MULTIPV: u32 = 5;

/// How long the engine should think about a position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThinkLimit {
    /// Search for this many seconds (`go movetime`).
    Time(f64),
    /// Search to this depth (`go depth`).
    Depth(u32),
    /// Search until the user presses Stop (`go infinite`).
    Infinite,
}

impl ThinkLimit {
    /// Parse a label from [`LIMIT_CHOICES`], e.g. `"2.0 s"`, `"Depth 22"`,
    /// a custom `"12.5 s"` / `"Depth 30"`, or `"Infinite"`.
    pub fn from_choice(choice: &str) -> Option<Self> {
        let choice = choice.trim();
        if choice.eq_ignore_ascii_case("infinite") {
            return Some(ThinkLimit::Infinite);
        }
        if let Some(rest) = choice.strip_prefix("Depth") {
            rest.trim()
                .parse::<u32>()
                .ok()
                .filter(|depth| *depth > 0)
                .map(ThinkLimit::Depth)
        } else {
            choice
                .strip_suffix('s')
                .or_else(|| choice.strip_suffix('S'))
                .map(str::trim)?
                .parse::<f64>()
                .ok()
                .filter(|seconds| *seconds > 0.0 && seconds.is_finite())
                .map(ThinkLimit::Time)
        }
    }

    /// The matching `go ...` UCI command.
    pub fn go_command(self) -> String {
        match self {
            ThinkLimit::Time(seconds) => {
                format!("go movetime {}", (seconds * 1000.0).round() as u64)
            }
            ThinkLimit::Depth(depth) => format!("go depth {depth}"),
            ThinkLimit::Infinite => "go infinite".to_owned(),
        }
    }

    /// Label shown in the thinking-time picker for this limit.
    pub fn label(self) -> String {
        match self {
            ThinkLimit::Time(seconds) => format!("{seconds:.1} s"),
            ThinkLimit::Depth(depth) => format!("Depth {depth}"),
            ThinkLimit::Infinite => "Infinite".to_owned(),
        }
    }
}

/// Messages from the engine threads to the UI.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// `id name ...` reported during the UCI handshake.
    Name(String),
    /// One `option name ...` declaration reported during the handshake.
    Option(UciOption),
    /// `uciok`: all options are known and the engine accepts commands.
    Ready,
    Info {
        gen: u64,
        info: InfoUpdate,
    },
    SearchFinished {
        gen: u64,
    },
    Exited {
        gen: u64,
        message: String,
    },
}

enum Command {
    Analyze {
        gen: u64,
        fen: String,
        limit: ThinkLimit,
    },
    Stop,
    SetOption {
        name: String,
        value: String,
    },
    Button {
        name: String,
    },
    Quit,
}

#[derive(Default)]
struct SearchState {
    active_gen: u64,
    searching: bool,
}

struct Shared {
    state: Mutex<SearchState>,
    cv: Condvar,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, SearchState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Wait until the engine has acknowledged that it stopped searching.
fn wait_until_idle(shared: &Shared, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut state = shared.lock();
    while state.searching {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let (guard, _) = shared
            .cv
            .wait_timeout(state, deadline - now)
            .unwrap_or_else(|e| e.into_inner());
        state = guard;
    }
}

/// Handle to a running engine process. Dropping it shuts the engine down.
pub struct EngineHandle {
    tx: Sender<Command>,
    writer: Option<JoinHandle<()>>,
    pub path: PathBuf,
}

impl EngineHandle {
    /// Start `path`, configure Threads/Hash/MultiPV and return a handle plus
    /// the channel that delivers [`EngineEvent`]s.
    pub fn spawn(
        path: &Path,
        threads: u32,
        hash_mb: u32,
        multipv: u32,
    ) -> Result<(EngineHandle, Receiver<EngineEvent>), String> {
        let mut command = ProcessCommand::new(path);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = command
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", path.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Engine has no standard input.".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Engine has no standard output.".to_owned())?;

        let (tx, cmd_rx) = mpsc::channel::<Command>();
        let (ev_tx, ev_rx) = mpsc::channel::<EngineEvent>();
        let shared = Arc::new(Shared {
            state: Mutex::new(SearchState::default()),
            cv: Condvar::new(),
        });

        let reader_shared = Arc::clone(&shared);
        let reader_tx = ev_tx.clone();
        thread::spawn(move || reader_loop(stdout, reader_tx, reader_shared));

        let writer_shared = Arc::clone(&shared);
        let writer = thread::spawn(move || {
            writer_loop(
                child,
                stdin,
                cmd_rx,
                writer_shared,
                threads,
                hash_mb,
                multipv,
            )
        });

        Ok((
            EngineHandle {
                tx,
                writer: Some(writer),
                path: path.to_path_buf(),
            },
            ev_rx,
        ))
    }

    /// Ask the engine to analyse `fen`; interrupts any previous search.
    pub fn analyze(&self, gen: u64, fen: String, limit: ThinkLimit) {
        let _ = self.tx.send(Command::Analyze { gen, fen, limit });
    }

    /// Ask the engine to stop the current search (`stop`) without starting a
    /// new one. The running search still reports `bestmove`.
    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }

    /// Change a UCI option on the running engine.
    pub fn set_option(&self, name: &str, value: &str) {
        let _ = self.tx.send(Command::SetOption {
            name: name.to_owned(),
            value: value.replace(['\r', '\n'], " "),
        });
    }

    /// Trigger a UCI `button` option (no value is sent).
    pub fn press_button(&self, name: &str) {
        let _ = self.tx.send(Command::Button {
            name: name.to_owned(),
        });
    }

    /// Politely stop the engine and wait briefly for it to exit.
    pub fn shutdown(&mut self) {
        let Some(writer) = self.writer.take() else {
            return;
        };
        let _ = self.tx.send(Command::Quit);
        let deadline = Instant::now() + Duration::from_millis(1500);
        while !writer.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if writer.is_finished() {
            let _ = writer.join();
        }
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn reader_loop(stdout: std::process::ChildStdout, ev_tx: Sender<EngineEvent>, shared: Arc<Shared>) {
    let reader = BufReader::new(stdout);
    for line in reader.lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(info) = parse_info_line(line) {
            let gen = shared.lock().active_gen;
            let _ = ev_tx.send(EngineEvent::Info { gen, info });
        } else if line.starts_with("bestmove") {
            let gen = {
                let mut state = shared.lock();
                state.searching = false;
                state.active_gen
            };
            shared.cv.notify_all();
            let _ = ev_tx.send(EngineEvent::SearchFinished { gen });
        } else if line == "uciok" {
            let _ = ev_tx.send(EngineEvent::Ready);
        } else if line.starts_with("option ") {
            if let Some(option) = parse_option_line(line) {
                let _ = ev_tx.send(EngineEvent::Option(option));
            }
        } else if let Some(name) = parse_id_name(line) {
            let _ = ev_tx.send(EngineEvent::Name(name.to_owned()));
        }
    }

    let gen = {
        let mut state = shared.lock();
        state.searching = false;
        state.active_gen
    };
    shared.cv.notify_all();
    let _ = ev_tx.send(EngineEvent::Exited {
        gen,
        message: "the engine process ended".to_owned(),
    });
}

#[allow(clippy::too_many_arguments)]
fn writer_loop(
    mut child: Child,
    mut stdin: std::process::ChildStdin,
    cmd_rx: Receiver<Command>,
    shared: Arc<Shared>,
    threads: u32,
    hash_mb: u32,
    multipv: u32,
) {
    let mut write =
        |line: &str| -> bool { writeln!(stdin, "{line}").is_ok() && stdin.flush().is_ok() };

    // UCI handshake and initial engine options.
    let mut ok = write("uci");
    ok &= write(&format!("setoption name Threads value {threads}"));
    ok &= write(&format!("setoption name Hash value {hash_mb}"));
    ok &= write(&format!("setoption name MultiPV value {multipv}"));
    ok &= write("isready");

    if ok {
        'outer: while let Ok(first) = cmd_rx.recv() {
            let mut current = first;
            let mut options: Vec<String> = Vec::new();
            let mut latest: Option<(u64, String, ThinkLimit)> = None;
            let mut quit = false;

            // Coalesce everything already queued: only the newest analysis runs
            // and options are applied in order.
            loop {
                match current {
                    Command::Quit => {
                        quit = true;
                        break;
                    }
                    Command::SetOption { name, value } => {
                        options.push(format!("setoption name {name} value {value}"));
                    }
                    Command::Button { name } => {
                        options.push(format!("setoption name {name}"));
                    }
                    // Stop only interrupts the running search (handled below
                    // when no newer analysis request replaces it).
                    Command::Stop => {}
                    Command::Analyze { gen, fen, limit } => latest = Some((gen, fen, limit)),
                }
                match cmd_rx.try_recv() {
                    Ok(next) => current = next,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        quit = true;
                        break;
                    }
                }
            }
            if quit {
                break;
            }

            // Interrupt the running search and wait until the engine has
            // acknowledged with `bestmove`, so it is idle for option changes
            // and stale `info` lines are not tagged with the new gen.
            if shared.lock().searching {
                if !write("stop") {
                    break;
                }
                wait_until_idle(&shared, Duration::from_secs(3));
                // A newer request may have arrived while we waited for `stop`.
                loop {
                    match cmd_rx.try_recv() {
                        Ok(Command::Quit) | Err(TryRecvError::Disconnected) => {
                            quit = true;
                            break;
                        }
                        Ok(Command::SetOption { name, value }) => {
                            options.push(format!("setoption name {name} value {value}"));
                        }
                        Ok(Command::Button { name }) => {
                            options.push(format!("setoption name {name}"));
                        }
                        Ok(Command::Stop) => {}
                        Ok(Command::Analyze { gen, fen, limit }) => {
                            latest = Some((gen, fen, limit));
                        }
                        Err(TryRecvError::Empty) => break,
                    }
                }
            }
            if quit {
                break;
            }

            for option in &options {
                if !write(option) {
                    break 'outer;
                }
            }
            let Some((gen, fen, limit)) = latest else {
                continue;
            };

            {
                let mut state = shared.lock();
                state.active_gen = gen;
                state.searching = true;
            }
            if !write(&format!("position fen {fen}")) {
                break;
            }
            if !write(&limit.go_command()) {
                break;
            }
        }
    }

    // Shut down: ask nicely, then make sure the process is gone.
    let _ = writeln!(stdin, "quit");
    let _ = stdin.flush();
    drop(stdin);

    let deadline = Instant::now() + Duration::from_millis(1200);
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_limit_choice_parses() {
        for choice in LIMIT_CHOICES {
            assert!(ThinkLimit::from_choice(choice).is_some(), "{choice}");
        }
        assert_eq!(
            ThinkLimit::from_choice("2.0 s"),
            Some(ThinkLimit::Time(2.0))
        );
        assert_eq!(
            ThinkLimit::from_choice("Depth 22"),
            Some(ThinkLimit::Depth(22))
        );
        assert_eq!(
            ThinkLimit::from_choice(" 1.0 s "),
            Some(ThinkLimit::Time(1.0))
        );
        assert_eq!(ThinkLimit::from_choice("0 s"), None);
        assert_eq!(ThinkLimit::from_choice("Depth 0"), None);
        assert_eq!(ThinkLimit::from_choice("Depth x"), None);
        assert_eq!(ThinkLimit::from_choice("forever"), None);
        assert_eq!(ThinkLimit::from_choice("nan s"), None);
        assert_eq!(
            ThinkLimit::from_choice("Infinite"),
            Some(ThinkLimit::Infinite)
        );
        assert_eq!(
            ThinkLimit::from_choice("infinite"),
            Some(ThinkLimit::Infinite)
        );
        // Custom times and depths are accepted.
        assert_eq!(
            ThinkLimit::from_choice("12.5 s"),
            Some(ThinkLimit::Time(12.5))
        );
        assert_eq!(
            ThinkLimit::from_choice("Depth 30"),
            Some(ThinkLimit::Depth(30))
        );
    }

    #[test]
    fn go_commands_are_valid_uci() {
        assert_eq!(ThinkLimit::Time(2.0).go_command(), "go movetime 2000");
        assert_eq!(ThinkLimit::Time(0.5).go_command(), "go movetime 500");
        assert_eq!(ThinkLimit::Depth(18).go_command(), "go depth 18");
        assert_eq!(ThinkLimit::Infinite.go_command(), "go infinite");
        assert_eq!(ThinkLimit::Infinite.label(), "Infinite");
        assert_eq!(ThinkLimit::Time(12.5).label(), "12.5 s");
        assert_eq!(ThinkLimit::Depth(30).label(), "Depth 30");
    }

    #[test]
    fn multipv_bounds_are_sane() {
        assert!((1..=MAX_MULTIPV).contains(&DEFAULT_MULTIPV));
    }
}
