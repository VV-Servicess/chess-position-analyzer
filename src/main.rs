// Hide the console window in release builds on Windows; debug builds keep it
// so `--help` and `--version` can be read from a terminal while developing.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

use chess_position_analyzer::app::{AnalyzerApp, StartupOptions};
use chess_position_analyzer::fen::parse_fen;
use chess_position_analyzer::{APP_NAME, VERSION};

#[derive(Debug, Default, PartialEq, Eq)]
struct Cli {
    fen: Option<String>,
    pgn: Option<String>,
    engine: Option<String>,
    threads: Option<u32>,
    hash_mb: Option<u32>,
    flip: bool,
    portable: bool,
    help: bool,
    version: bool,
}

const HELP: &str = "\
Analyse chess positions with Stockfish in a desktop window.

Usage:
  chess-position-analyzer [OPTIONS] [FEN]

Arguments:
  [FEN]              FEN string (or a Lichess analysis URL) to open with

Options:
  --fen <FEN>        same as the positional argument, for convenience
  --pgn <FILE>       open a PGN file and load its first game
  --engine <PATH>    path to a UCI engine executable (or set STOCKFISH_PATH;
                     otherwise auto-detected, and downloaded if missing)
  --threads <N>      Stockfish threads (default: saved setting, initially 6)
  --hash <MB>        Stockfish hash size in MB (default: saved setting, initially 1024)
  --flip             show the board from Black's side
  --portable         store config, logs and caches next to the executable
                     (also enabled by CPA_PORTABLE=1 or a portable.flag file)
  -h, --help         print this help and exit
  -V, --version      print the version and exit
";

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut positional: Option<String> = None;
    let mut args = args.into_iter();
    let mut only_positional = false;

    while let Some(arg) = args.next() {
        if !only_positional && arg == "--" {
            only_positional = true;
            continue;
        }
        if !only_positional && arg.starts_with('-') && arg != "-" {
            let (flag, inline_value) = match arg.split_once('=') {
                Some((flag, value)) => (flag.to_owned(), Some(value.to_owned())),
                None => (arg.clone(), None),
            };
            let mut take_value = |name: &str| -> Result<String, String> {
                if let Some(value) = inline_value.clone() {
                    return Ok(value);
                }
                args.next()
                    .ok_or_else(|| format!("option {name} needs a value"))
            };
            match flag.as_str() {
                "-h" | "--help" => cli.help = true,
                "-V" | "--version" => cli.version = true,
                "--flip" => cli.flip = true,
                "--portable" => cli.portable = true,
                "--fen" => cli.fen = Some(take_value("--fen")?),
                "--pgn" => cli.pgn = Some(take_value("--pgn")?),
                "--engine" => cli.engine = Some(take_value("--engine")?),
                "--threads" => {
                    let value = take_value("--threads")?;
                    let parsed = value
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| format!("invalid value for --threads: {value}"))?;
                    cli.threads = Some(parsed);
                }
                "--hash" => {
                    let value = take_value("--hash")?;
                    let parsed = value
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| format!("invalid value for --hash: {value}"))?;
                    cli.hash_mb = Some(parsed);
                }
                other => return Err(format!("unknown option: {other}")),
            }
        } else if positional.is_none() {
            positional = Some(arg);
        } else {
            return Err(format!(
                "unexpected argument: {arg} (quote FENs that contain spaces)"
            ));
        }
    }

    if cli.fen.is_none() {
        cli.fen = positional;
    }
    Ok(cli)
}

fn main() -> ExitCode {
    let cli = match parse_args(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("error: {message}\n\nTry 'chess-position-analyzer --help'.");
            return ExitCode::from(2);
        }
    };
    if cli.help {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if cli.version {
        println!("chess-position-analyzer {VERSION}");
        return ExitCode::SUCCESS;
    }

    chess_position_analyzer::paths::init_portable(cli.portable);

    let fen = cli.fen.and_then(|raw| match parse_fen(&raw) {
        Ok(fen) => Some(fen),
        Err(error) => {
            eprintln!("warning: could not read FEN ({error}); opening default position.");
            None
        }
    });

    let pgn = cli
        .pgn
        .and_then(|path| match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) => {
                eprintln!("warning: could not read PGN file {path}: {error}");
                None
            }
        });

    let options = StartupOptions {
        fen,
        engine: cli.engine,
        threads: cli.threads,
        hash_mb: cli.hash_mb,
        flip: cli.flip,
        pgn,
    };

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_inner_size([1240.0, 840.0])
        .with_min_inner_size([1040.0, 720.0])
        .with_app_id("chess-position-analyzer");
    if let Some(icon) = chess_position_analyzer::icon::app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let result = eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| Ok(Box::new(AnalyzerApp::new(cc, options)))),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: could not start the window: {error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, String> {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_all_options() {
        let cli = parse(&[
            "--fen",
            "startpos-like",
            "--engine=C:\\sf.exe",
            "--threads",
            "4",
            "--hash=512",
            "--flip",
        ])
        .unwrap();
        assert_eq!(cli.fen.as_deref(), Some("startpos-like"));
        assert_eq!(cli.engine.as_deref(), Some("C:\\sf.exe"));
        assert_eq!(cli.threads, Some(4));
        assert_eq!(cli.hash_mb, Some(512));
        assert!(cli.flip);
        assert!(!cli.help);
        let cli = parse(&["--pgn", "study.pgn"]).unwrap();
        assert_eq!(cli.pgn.as_deref(), Some("study.pgn"));
    }

    #[test]
    fn positional_fen_and_double_dash() {
        let cli = parse(&["8/8/8/8/8/8/8/K6k w - - 0 1"]).unwrap();
        assert_eq!(cli.fen.as_deref(), Some("8/8/8/8/8/8/8/K6k w - - 0 1"));
        let cli = parse(&["--", "--odd-fen"]).unwrap();
        assert_eq!(cli.fen.as_deref(), Some("--odd-fen"));
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse(&["--threads", "0"]).is_err());
        assert!(parse(&["--threads", "abc"]).is_err());
        assert!(parse(&["--hash"]).is_err());
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["one", "two"]).is_err());
    }

    #[test]
    fn help_and_version_flags() {
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["-h"]).unwrap().help);
        assert!(parse(&["--version"]).unwrap().version);
        assert!(parse(&["-V"]).unwrap().version);
    }
}
