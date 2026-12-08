use std::env;
use std::fs;
use std::path::PathBuf;

use melo_song_assembler::{
    assemble_bundle, run_external_pattern_analyzer_with_timeout, validate_bundle, AssemblerError,
    BuildOptions, DEFAULT_PATTERN_ANALYZER_TIMEOUT_SECONDS,
};

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), AssemblerError> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--help") | Some("-h") => {
            print_help();
            Ok(())
        }
        Some("assemble") => {
            let (source, out, acquisition_note, pattern_analyzer, pattern_timeout_seconds) =
                parse_assemble_args(&args[1..])?;
            let options = BuildOptions::new(source, out)
                .with_acquisition_note(acquisition_note)
                .with_pattern_analyzer(pattern_analyzer)
                .with_pattern_analyzer_timeout_seconds(pattern_timeout_seconds);
            let bundle = assemble_bundle(&options)?;
            println!(
                "created MeloPresto Song Assembler bundle at {}",
                bundle.bundle_dir.display()
            );
            Ok(())
        }
        Some("analyze-patterns") => {
            let (source, out, pattern_analyzer, pattern_timeout_seconds) =
                parse_analyze_patterns_args(&args[1..])?;
            let summary = run_external_pattern_analyzer_with_timeout(
                &source,
                &out,
                &pattern_analyzer,
                pattern_timeout_seconds,
            )?;
            let json = serde_json::to_string_pretty(&summary)?;
            fs::write(out.join("pattern_analysis.json"), format!("{json}\n"))?;
            println!("created pattern analysis at {}", out.display());
            Ok(())
        }
        Some("validate") => {
            let bundle_dir = parse_validate_args(&args[1..])?;
            validate_bundle(&bundle_dir)?;
            println!("valid MeloPresto Song Assembler bundle at {}", bundle_dir.display());
            Ok(())
        }
        Some(command) => Err(AssemblerError::Usage(format!(
            "unknown command '{command}'. Run melo-song-assembler --help"
        ))),
    }
}

fn parse_assemble_args(
    args: &[String],
) -> Result<
    (
        PathBuf,
        PathBuf,
        Option<String>,
        Option<PathBuf>,
        Option<u64>,
    ),
    AssemblerError,
> {
    let mut source = None;
    let mut out = None;
    let mut acquisition_note = None;
    let mut pattern_analyzer = None;
    let mut pattern_timeout_seconds = Some(DEFAULT_PATTERN_ANALYZER_TIMEOUT_SECONDS);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--source" => {
                i += 1;
                source = args.get(i).map(PathBuf::from);
            }
            "--out" => {
                i += 1;
                out = args.get(i).map(PathBuf::from);
            }
            "--acquisition-note" => {
                i += 1;
                acquisition_note = args.get(i).cloned();
            }
            "--pattern-analyzer" => {
                i += 1;
                pattern_analyzer = args.get(i).map(PathBuf::from);
            }
            "--pattern-timeout-seconds" => {
                i += 1;
                pattern_timeout_seconds = Some(parse_timeout_seconds(args.get(i))?);
            }
            "--no-pattern-timeout" => {
                pattern_timeout_seconds = None;
            }
            other => {
                return Err(AssemblerError::Usage(format!(
                    "unexpected assemble argument '{other}'"
                )));
            }
        }
        i += 1;
    }
    match (source, out) {
        (Some(source), Some(out)) => Ok((
            source,
            out,
            acquisition_note,
            pattern_analyzer,
            pattern_timeout_seconds,
        )),
        _ => Err(AssemblerError::Usage(
            "assemble requires --source <path> and --out <directory>".to_string(),
        )),
    }
}

fn parse_analyze_patterns_args(
    args: &[String],
) -> Result<(PathBuf, PathBuf, PathBuf, Option<u64>), AssemblerError> {
    let mut source = None;
    let mut out = None;
    let mut pattern_analyzer = None;
    let mut pattern_timeout_seconds = Some(DEFAULT_PATTERN_ANALYZER_TIMEOUT_SECONDS);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--source" => {
                i += 1;
                source = args.get(i).map(PathBuf::from);
            }
            "--out" => {
                i += 1;
                out = args.get(i).map(PathBuf::from);
            }
            "--pattern-analyzer" => {
                i += 1;
                pattern_analyzer = args.get(i).map(PathBuf::from);
            }
            "--pattern-timeout-seconds" => {
                i += 1;
                pattern_timeout_seconds = Some(parse_timeout_seconds(args.get(i))?);
            }
            "--no-pattern-timeout" => {
                pattern_timeout_seconds = None;
            }
            other => {
                return Err(AssemblerError::Usage(format!(
                    "unexpected analyze-patterns argument '{other}'"
                )));
            }
        }
        i += 1;
    }
    match (source, out, pattern_analyzer) {
        (Some(source), Some(out), Some(pattern_analyzer)) => {
            Ok((source, out, pattern_analyzer, pattern_timeout_seconds))
        }
        _ => Err(AssemblerError::Usage(
            "analyze-patterns requires --source <path>, --out <directory>, and --pattern-analyzer <executable>".to_string(),
        )),
    }
}

fn parse_timeout_seconds(value: Option<&String>) -> Result<u64, AssemblerError> {
    let value = value.ok_or_else(|| {
        AssemblerError::Usage("--pattern-timeout-seconds requires a value".to_string())
    })?;
    let seconds = value.parse::<u64>().map_err(|_| {
        AssemblerError::Usage("--pattern-timeout-seconds requires a positive integer".to_string())
    })?;
    if seconds == 0 {
        return Err(AssemblerError::Usage(
            "--pattern-timeout-seconds must be greater than zero".to_string(),
        ));
    }
    Ok(seconds)
}

fn parse_validate_args(args: &[String]) -> Result<PathBuf, AssemblerError> {
    let mut bundle = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bundle" => {
                i += 1;
                bundle = args.get(i).map(PathBuf::from);
            }
            other => {
                return Err(AssemblerError::Usage(format!(
                    "unexpected validate argument '{other}'"
                )));
            }
        }
        i += 1;
    }
    bundle
        .ok_or_else(|| AssemblerError::Usage("validate requires --bundle <directory>".to_string()))
}

fn print_help() {
    println!("MeloPresto Song Assembler");
    println!();
    println!("Usage:");
    println!("  melo-song-assembler assemble --source <path> --out <directory> [--acquisition-note <text>] [--pattern-analyzer <executable>] [--pattern-timeout-seconds <seconds>|--no-pattern-timeout]");
    println!(
        "  melo-song-assembler analyze-patterns --source <path> --out <directory> --pattern-analyzer <executable> [--pattern-timeout-seconds <seconds>|--no-pattern-timeout]"
    );
    println!("  melo-song-assembler validate --bundle <directory>");
}
