use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: &str = "JiMSongAssemblerBundle/v1";
pub const DEFAULT_RIGHTS_STATUS: &str = "rights-uncleared";
pub const ARRANGEMENT_STATUS: &str = "user-local scholarly arrangement";
pub const ANALYZER_STATUS: &str = "deferred";
pub const EXTERNAL_PATTERN_ANALYZER_STATUS: &str = "external-pattern-analysis-complete";
pub const EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS: &str =
    "external-pattern-analysis-complete-with-warning";
pub const DEFAULT_PATTERN_ANALYZER_TIMEOUT_SECONDS: u64 = 300;
pub const PUBLICATION_WARNING: &str = "MeloPresto analysis does not clear publication rights. Public distribution requires source rights clearance by the user or publisher.";

const KNOWN_DSQVIVAL_FILES: &[&str] = &[
    "melody.txt",
    "finalized_chord.txt",
    "analyzed_key.txt",
    "tempo.txt",
    "human_label1.txt",
    "human_label2.txt",
];

const KNOWN_POP909_ORIGINAL_FILES: &[&str] = &[
    "beat_audio.txt",
    "beat_midi.txt",
    "chord_audio.txt",
    "chord_midi.txt",
    "key_audio.txt",
];

#[derive(Debug)]
pub enum AssemblerError {
    Io(io::Error),
    Json(serde_json::Error),
    Usage(String),
    InvalidInput(String),
    InvalidBundle(String),
}

impl fmt::Display for AssemblerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssemblerError::Io(err) => write!(f, "{err}"),
            AssemblerError::Json(err) => write!(f, "{err}"),
            AssemblerError::Usage(msg) => write!(f, "{msg}"),
            AssemblerError::InvalidInput(msg) => write!(f, "{msg}"),
            AssemblerError::InvalidBundle(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for AssemblerError {}

impl From<io::Error> for AssemblerError {
    fn from(value: io::Error) -> Self {
        AssemblerError::Io(value)
    }
}

impl From<serde_json::Error> for AssemblerError {
    fn from(value: serde_json::Error) -> Self {
        AssemblerError::Json(value)
    }
}

#[derive(Debug, Clone)]
pub struct BuildOptions {
    pub source_path: PathBuf,
    pub out_dir: PathBuf,
    pub acquisition_note: Option<String>,
    pub created_at: Option<String>,
    pub pattern_analyzer_path: Option<PathBuf>,
    pub pattern_analyzer_timeout_seconds: Option<u64>,
}

impl BuildOptions {
    pub fn new(source_path: impl Into<PathBuf>, out_dir: impl Into<PathBuf>) -> Self {
        Self {
            source_path: source_path.into(),
            out_dir: out_dir.into(),
            acquisition_note: None,
            created_at: None,
            pattern_analyzer_path: None,
            pattern_analyzer_timeout_seconds: Some(DEFAULT_PATTERN_ANALYZER_TIMEOUT_SECONDS),
        }
    }

    pub fn with_acquisition_note(mut self, note: Option<String>) -> Self {
        self.acquisition_note = note;
        self
    }

    pub fn with_created_at(mut self, created_at: impl Into<String>) -> Self {
        self.created_at = Some(created_at.into());
        self
    }

    pub fn with_pattern_analyzer(mut self, analyzer_path: Option<PathBuf>) -> Self {
        self.pattern_analyzer_path = analyzer_path;
        self
    }

    pub fn with_pattern_analyzer_timeout_seconds(mut self, timeout_seconds: Option<u64>) -> Self {
        self.pattern_analyzer_timeout_seconds = timeout_seconds;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleResult {
    pub bundle_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub format: String,
    pub created_at: String,
    pub tool: ToolInfo,
    pub source_count: usize,
    pub rights_status: String,
    pub arrangement_status: String,
    pub analyzer_status: String,
    pub required_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ToolInfo {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct ArrangementMetadata {
    pub arrangement_status: String,
    #[serde(rename = "official_jims_canonical")]
    pub official_melo_canonical: bool,
    pub output_kind: String,
    pub source_summary: String,
    pub analyzer_status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct SourcesDocument {
    pub sources: Vec<SourceRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct SourceRecord {
    pub source_id: String,
    pub path: String,
    pub observed_type: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    pub content_fingerprint: Option<String>,
    pub analysis_status: String,
    pub detected_files: Vec<DetectedFile>,
    pub acquisition_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct DetectedFile {
    pub name: String,
    pub present: bool,
    pub size_bytes: Option<u64>,
    pub content_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct RightsProvenance {
    pub default_rights_status: String,
    pub publication_warning: String,
    pub entries: Vec<RightsEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct RightsEntry {
    pub source_id: String,
    pub rights_status: String,
    pub source_path: String,
    pub source_claim: Option<String>,
    pub provenance_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PatternAnalysisSummary {
    pub analyzer_kind: String,
    pub analyzer_executable: String,
    pub input_path: String,
    pub output_files: Vec<String>,
    pub phrase_string: String,
    pub cost: Option<f64>,
    pub match_score: Option<f64>,
    pub analyzer_exit_status: String,
    pub analyzer_completed_successfully: bool,
    pub analyzer_warning: Option<String>,
}

pub fn assemble_bundle(options: &BuildOptions) -> Result<BundleResult, AssemblerError> {
    let source_path = options.source_path.canonicalize().map_err(|err| {
        AssemblerError::InvalidInput(format!(
            "source path '{}' is not readable: {err}",
            options.source_path.display()
        ))
    })?;
    if options.out_dir.exists() {
        if !options.out_dir.is_dir() {
            return Err(AssemblerError::InvalidInput(format!(
                "output path '{}' exists but is not a directory",
                options.out_dir.display()
            )));
        }
    } else {
        fs::create_dir_all(&options.out_dir)?;
    }

    let mut source = inspect_source(&source_path, options.acquisition_note.clone())?;
    let pattern_analysis = if let Some(analyzer_path) = &options.pattern_analyzer_path {
        let summary = run_external_pattern_analyzer_with_timeout(
            &source_path,
            &options.out_dir,
            analyzer_path,
            options.pattern_analyzer_timeout_seconds,
        )?;
        source.analysis_status = pattern_analyzer_status(&summary).to_string();
        Some(summary)
    } else {
        // A run without the analyzer must not inherit a previous run's
        // analysis artifacts: the on-disk file set always matches the
        // analyzer_status this run declares.
        for stale in ["pattern_analysis.json", "phrases.txt", "phrases_log.txt"] {
            let path = options.out_dir.join(stale);
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
        }
        None
    };
    let analyzer_status = pattern_analysis
        .as_ref()
        .map(pattern_analyzer_status)
        .unwrap_or(ANALYZER_STATUS);
    let required_files = required_bundle_files();
    let created_at = options.created_at.clone().unwrap_or_else(current_timestamp);
    let manifest = Manifest {
        format: FORMAT_VERSION.to_string(),
        created_at,
        tool: ToolInfo {
            name: "MeloPresto Song Assembler".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        },
        source_count: 1,
        rights_status: DEFAULT_RIGHTS_STATUS.to_string(),
        arrangement_status: ARRANGEMENT_STATUS.to_string(),
        analyzer_status: analyzer_status.to_string(),
        required_files: required_files.clone(),
    };
    let arrangement = ArrangementMetadata {
        arrangement_status: ARRANGEMENT_STATUS.to_string(),
        official_melo_canonical: false,
        output_kind: "folder bundle".to_string(),
        source_summary: source.observed_type.clone(),
        analyzer_status: analyzer_status.to_string(),
    };
    let sources = SourcesDocument {
        sources: vec![source.clone()],
    };
    let rights = RightsProvenance {
        default_rights_status: DEFAULT_RIGHTS_STATUS.to_string(),
        publication_warning: PUBLICATION_WARNING.to_string(),
        entries: vec![RightsEntry {
            source_id: source.source_id.clone(),
            rights_status: DEFAULT_RIGHTS_STATUS.to_string(),
            source_path: source.path.clone(),
            source_claim: None,
            provenance_note: "Local source registered by MeloPresto Song Assembler v1; no publication rights clearance inferred.".to_string(),
        }],
    };

    write_json(&options.out_dir.join("manifest.json"), &manifest)?;
    write_json(&options.out_dir.join("arrangement.json"), &arrangement)?;
    write_json(&options.out_dir.join("sources.json"), &sources)?;
    write_json(&options.out_dir.join("rights_provenance.json"), &rights)?;
    if let Some(summary) = &pattern_analysis {
        write_json(&options.out_dir.join("pattern_analysis.json"), summary)?;
    }
    write_report(
        &options.out_dir.join("report.md"),
        &manifest,
        &arrangement,
        &sources,
        &rights,
        pattern_analysis.as_ref(),
    )?;
    validate_bundle(&options.out_dir)?;
    Ok(BundleResult {
        bundle_dir: options.out_dir.clone(),
    })
}

pub fn validate_bundle(bundle_dir: &Path) -> Result<(), AssemblerError> {
    if !bundle_dir.is_dir() {
        return Err(AssemblerError::InvalidBundle(format!(
            "bundle path '{}' is not a directory",
            bundle_dir.display()
        )));
    }
    for file in required_bundle_files() {
        let path = bundle_dir.join(&file);
        if !path.is_file() {
            return Err(AssemblerError::InvalidBundle(format!(
                "missing required bundle file '{}'",
                path.display()
            )));
        }
    }
    let manifest: Manifest = read_json(&bundle_dir.join("manifest.json"))?;
    if manifest.format != FORMAT_VERSION {
        return Err(AssemblerError::InvalidBundle(
            "manifest format is not JiMSongAssemblerBundle/v1".to_string(),
        ));
    }
    if manifest.rights_status != DEFAULT_RIGHTS_STATUS {
        return Err(AssemblerError::InvalidBundle(
            "manifest rights_status must default to rights-uncleared".to_string(),
        ));
    }
    if manifest.arrangement_status != ARRANGEMENT_STATUS {
        return Err(AssemblerError::InvalidBundle(
            "manifest arrangement_status must be user-local scholarly arrangement".to_string(),
        ));
    }
    if manifest.analyzer_status != ANALYZER_STATUS
        && manifest.analyzer_status != EXTERNAL_PATTERN_ANALYZER_STATUS
        && manifest.analyzer_status != EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS
    {
        return Err(AssemblerError::InvalidBundle(
            "manifest analyzer_status is not recognized".to_string(),
        ));
    }
    let arrangement: ArrangementMetadata = read_json(&bundle_dir.join("arrangement.json"))?;
    if arrangement.official_melo_canonical {
        return Err(AssemblerError::InvalidBundle(
            "arrangement must not claim MeloPresto-official canonical status".to_string(),
        ));
    }
    let sources: SourcesDocument = read_json(&bundle_dir.join("sources.json"))?;
    if sources.sources.is_empty() {
        return Err(AssemblerError::InvalidBundle(
            "sources.json must contain at least one source".to_string(),
        ));
    }
    let rights: RightsProvenance = read_json(&bundle_dir.join("rights_provenance.json"))?;
    if rights.default_rights_status != DEFAULT_RIGHTS_STATUS {
        return Err(AssemblerError::InvalidBundle(
            "rights ledger must default to rights-uncleared".to_string(),
        ));
    }
    if !rights
        .publication_warning
        .contains("does not clear publication rights")
    {
        return Err(AssemblerError::InvalidBundle(
            "rights ledger publication warning is missing".to_string(),
        ));
    }
    if manifest.analyzer_status == EXTERNAL_PATTERN_ANALYZER_STATUS
        || manifest.analyzer_status == EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS
    {
        for file in ["pattern_analysis.json", "phrases.txt", "phrases_log.txt"] {
            let path = bundle_dir.join(file);
            if !path.is_file() {
                return Err(AssemblerError::InvalidBundle(format!(
                    "missing external pattern-analysis file '{}'",
                    path.display()
                )));
            }
        }
        let summary: PatternAnalysisSummary = read_json(&bundle_dir.join("pattern_analysis.json"))?;
        if summary.phrase_string.trim().is_empty() {
            return Err(AssemblerError::InvalidBundle(
                "pattern_analysis.json phrase_string must not be empty".to_string(),
            ));
        }
        if manifest.analyzer_status == EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS
            && summary
                .analyzer_warning
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(AssemblerError::InvalidBundle(
                "warning analyzer status requires analyzer_warning".to_string(),
            ));
        }
        if manifest.analyzer_status == EXTERNAL_PATTERN_ANALYZER_STATUS
            && !summary.analyzer_completed_successfully
        {
            return Err(AssemblerError::InvalidBundle(
                "clean analyzer status requires successful analyzer completion".to_string(),
            ));
        }
        if manifest.analyzer_status == EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS
            && summary.analyzer_completed_successfully
        {
            return Err(AssemblerError::InvalidBundle(
                "warning analyzer status requires unsuccessful analyzer completion".to_string(),
            ));
        }
    }
    Ok(())
}

pub fn run_external_pattern_analyzer_with_timeout(
    source_path: &Path,
    out_dir: &Path,
    analyzer_path: &Path,
    timeout_seconds: Option<u64>,
) -> Result<PatternAnalysisSummary, AssemblerError> {
    if !source_path.is_dir() {
        return Err(AssemblerError::InvalidInput(
            "external pattern analyzer requires a directory source".to_string(),
        ));
    }
    for file in ["melody.txt", "finalized_chord.txt", "analyzed_key.txt"] {
        let path = source_path.join(file);
        if !path.is_file() {
            return Err(AssemblerError::InvalidInput(format!(
                "external pattern analyzer requires '{}'",
                path.display()
            )));
        }
    }
    let analyzer = analyzer_path.canonicalize().map_err(|err| {
        AssemblerError::InvalidInput(format!(
            "pattern analyzer executable '{}' is not readable: {err}",
            analyzer_path.display()
        ))
    })?;
    if !out_dir.exists() {
        fs::create_dir_all(out_dir)?;
    }
    let run_result = run_command_with_optional_timeout(
        Command::new(&analyzer)
            .arg(source_path)
            .arg(out_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
        timeout_seconds,
    )
    .map_err(|err| {
        AssemblerError::InvalidInput(format!(
            "failed to run pattern analyzer '{}': {err}",
            analyzer.display()
        ))
    })?;

    let phrases_path = out_dir.join("phrases.txt");
    let log_path = out_dir.join("phrases_log.txt");
    let parsed_output = parse_pattern_analyzer_output(&phrases_path, &log_path);
    match (parsed_output, run_result) {
        (Ok((phrase_string, cost, match_score)), AnalyzerRunResult::Completed(output)) => {
            let exit_status = describe_exit_status(&output.status);
            let (completed, warning) = if output.status.success() {
                (true, None)
            } else {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                (
                    false,
                    Some(format!(
                        "pattern analyzer wrote usable output but exited with {exit_status}: {}{}",
                        stdout, stderr
                    )),
                )
            };
            Ok(PatternAnalysisSummary {
                analyzer_kind: "ThomasLee external pattern_analyzer executable".to_string(),
                analyzer_executable: analyzer.display().to_string(),
                input_path: source_path.display().to_string(),
                output_files: vec!["phrases.txt".to_string(), "phrases_log.txt".to_string()],
                phrase_string,
                cost,
                match_score,
                analyzer_exit_status: exit_status,
                analyzer_completed_successfully: completed,
                analyzer_warning: warning,
            })
        }
        (Ok((phrase_string, cost, match_score)), AnalyzerRunResult::TimedOut { timeout_seconds }) => {
            Ok(PatternAnalysisSummary {
                analyzer_kind: "ThomasLee external pattern_analyzer executable".to_string(),
                analyzer_executable: analyzer.display().to_string(),
                input_path: source_path.display().to_string(),
                output_files: vec!["phrases.txt".to_string(), "phrases_log.txt".to_string()],
                phrase_string,
                cost,
                match_score,
                analyzer_exit_status: format!("timeout:{timeout_seconds}s"),
                analyzer_completed_successfully: false,
                analyzer_warning: Some(format!(
                    "pattern analyzer timed out after {timeout_seconds} seconds but wrote usable output"
                )),
            })
        }
        (Err(output_err), AnalyzerRunResult::Completed(output)) => {
            let exit_status = describe_exit_status(&output.status);
            if output.status.success() {
                Err(output_err)
            } else {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                Err(AssemblerError::InvalidInput(format!(
                    "pattern analyzer '{}' failed with {exit_status} and did not produce usable phrase output: {}{}",
                    analyzer.display(),
                    stdout,
                    stderr
                )))
            }
        }
        (Err(output_err), AnalyzerRunResult::TimedOut { timeout_seconds }) => Err(
            AssemblerError::InvalidInput(format!(
                "pattern analyzer '{}' timed out after {timeout_seconds} seconds and did not produce usable phrase output: {output_err}",
                analyzer.display()
            )),
        ),
    }
}

fn run_command_with_optional_timeout(
    command: &mut Command,
    timeout_seconds: Option<u64>,
) -> io::Result<AnalyzerRunResult> {
    let Some(timeout_seconds) = timeout_seconds else {
        return command.output().map(AnalyzerRunResult::Completed);
    };
    let mut child = command.spawn()?;
    let started_at = SystemTime::now();
    loop {
        if let Some(_status) = child.try_wait()? {
            return child.wait_with_output().map(AnalyzerRunResult::Completed);
        }
        let elapsed = started_at.elapsed().unwrap_or_default();
        if elapsed >= Duration::from_secs(timeout_seconds) {
            let _ = child.kill();
            let _ = child.wait_with_output();
            return Ok(AnalyzerRunResult::TimedOut { timeout_seconds });
        }
        thread::sleep(Duration::from_millis(100));
    }
}

enum AnalyzerRunResult {
    Completed(std::process::Output),
    TimedOut { timeout_seconds: u64 },
}

fn parse_pattern_analyzer_output(
    phrases_path: &Path,
    log_path: &Path,
) -> Result<(String, Option<f64>, Option<f64>), AssemblerError> {
    if !phrases_path.is_file() || !log_path.is_file() {
        return Err(AssemblerError::InvalidInput(
            "pattern analyzer did not produce phrases.txt and phrases_log.txt".to_string(),
        ));
    }
    let phrase_text = fs::read_to_string(phrases_path)?;
    let mut lines = phrase_text.lines();
    let phrase_string = lines.next().unwrap_or("").trim().to_string();
    let (cost, match_score) = parse_cost_line(lines.next().unwrap_or(""));
    if phrase_string.is_empty() {
        return Err(AssemblerError::InvalidInput(
            "pattern analyzer produced an empty phrase string".to_string(),
        ));
    }
    Ok((phrase_string, cost, match_score))
}

fn pattern_analyzer_status(summary: &PatternAnalysisSummary) -> &'static str {
    if summary.analyzer_completed_successfully {
        EXTERNAL_PATTERN_ANALYZER_STATUS
    } else {
        EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS
    }
}

fn describe_exit_status(status: &std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit:{code}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("signal:{signal}");
        }
    }
    "unknown".to_string()
}

fn parse_cost_line(line: &str) -> (Option<f64>, Option<f64>) {
    let mut cost = None;
    let mut match_score = None;
    let parts = line.split_whitespace().collect::<Vec<_>>();
    for pair in parts.windows(2) {
        match pair[0] {
            "cost" => cost = pair[1].parse().ok(),
            "match_score" => match_score = pair[1].parse().ok(),
            _ => {}
        }
    }
    (cost, match_score)
}

fn inspect_source(
    source_path: &Path,
    acquisition_note: Option<String>,
) -> Result<SourceRecord, AssemblerError> {
    if source_path.is_dir() {
        inspect_directory(source_path, acquisition_note)
    } else if source_path.is_file() {
        inspect_file(source_path, acquisition_note)
    } else {
        Err(AssemblerError::InvalidInput(format!(
            "source path '{}' is neither a file nor a directory",
            source_path.display()
        )))
    }
}

fn inspect_directory(
    source_path: &Path,
    acquisition_note: Option<String>,
) -> Result<SourceRecord, AssemblerError> {
    let mut detected_files = Vec::new();
    let pop909_original_files = pop909_original_file_names(source_path);
    for name in &pop909_original_files {
        detected_files.push(inspect_known_file(source_path, name)?);
    }
    for name in KNOWN_DSQVIVAL_FILES {
        detected_files.push(inspect_known_file(source_path, name)?);
    }

    let pop909_original_present = detected_files
        .iter()
        .filter(|file| pop909_original_files.iter().any(|name| name == &file.name) && file.present)
        .count();
    let dsqvival_present = detected_files
        .iter()
        .filter(|file| KNOWN_DSQVIVAL_FILES.contains(&file.name.as_str()) && file.present)
        .count();
    // DSQVival preprocessing writes its files IN PLACE inside POP909 song
    // folders that keep all the original markers, so a mixed folder is
    // dsqvival evidence, not original-POP909 evidence: compare counts.
    let observed_type = if dsqvival_present > pop909_original_present {
        "pop909-dsqvival-folder"
    } else if pop909_original_present >= 2 {
        "pop909-original-folder"
    } else if dsqvival_present > 0 {
        "pop909-dsqvival-folder"
    } else {
        "local-folder"
    };
    Ok(SourceRecord {
        source_id: "source-001".to_string(),
        path: source_path.display().to_string(),
        observed_type: observed_type.to_string(),
        kind: "directory".to_string(),
        size_bytes: None,
        content_fingerprint: None,
        analysis_status: ANALYZER_STATUS.to_string(),
        detected_files,
        acquisition_note,
    })
}

fn pop909_original_file_names(source_path: &Path) -> Vec<String> {
    let mut names = KNOWN_POP909_ORIGINAL_FILES
        .iter()
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    if let Some(song_id) = source_path.file_name().and_then(|name| name.to_str()) {
        if !song_id.is_empty() && song_id.chars().all(|ch| ch.is_ascii_digit()) {
            names.push(format!("{song_id}.mid"));
            names.push(format!("versions/{song_id}-v1.mid"));
            names.push(format!("versions/{song_id}-v2.mid"));
            names.push(format!("versions/{song_id}-v3.mid"));
        }
    }
    names
}

fn inspect_file(
    source_path: &Path,
    acquisition_note: Option<String>,
) -> Result<SourceRecord, AssemblerError> {
    let metadata = fs::metadata(source_path)?;
    let observed_type = classify_file(source_path);
    Ok(SourceRecord {
        source_id: "source-001".to_string(),
        path: source_path.display().to_string(),
        observed_type,
        kind: "file".to_string(),
        size_bytes: Some(metadata.len()),
        content_fingerprint: Some(fingerprint_file(source_path)?),
        analysis_status: ANALYZER_STATUS.to_string(),
        detected_files: Vec::new(),
        acquisition_note,
    })
}

fn inspect_known_file(dir: &Path, name: &str) -> Result<DetectedFile, AssemblerError> {
    let path = dir.join(name);
    if path.is_file() {
        let metadata = fs::metadata(&path)?;
        Ok(DetectedFile {
            name: name.to_string(),
            present: true,
            size_bytes: Some(metadata.len()),
            content_fingerprint: Some(fingerprint_file(&path)?),
        })
    } else {
        Ok(DetectedFile {
            name: name.to_string(),
            present: false,
            size_bytes: None,
            content_fingerprint: None,
        })
    }
}

fn classify_file(path: &Path) -> String {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
    {
        Some(ext) if ext == "mid" || ext == "midi" => "midi-file".to_string(),
        Some(ext) if ext == "musicxml" || ext == "xml" || ext == "mxl" => {
            "musicxml-file".to_string()
        }
        Some(ext) => format!("local-file-{ext}"),
        None => "local-file".to_string(),
    }
}

fn fingerprint_file(path: &Path) -> Result<String, AssemblerError> {
    let mut file = File::open(path)?;
    let mut hash = 0xcbf29ce484222325u64;
    let mut buffer = [0u8; 8192];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        for byte in &buffer[..read] {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    Ok(format!("fnv1a64:{hash:016x}"))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), AssemblerError> {
    let json = serde_json::to_string_pretty(value)?;
    fs::write(path, format!("{json}\n"))?;
    Ok(())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, AssemblerError> {
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

fn write_report(
    path: &Path,
    manifest: &Manifest,
    arrangement: &ArrangementMetadata,
    sources: &SourcesDocument,
    rights: &RightsProvenance,
    pattern_analysis: Option<&PatternAnalysisSummary>,
) -> Result<(), AssemblerError> {
    let mut report = String::new();
    report.push_str("# MeloPresto Song Assembler Report\n\n");
    report.push_str(&format!("Format: `{}`.\n\n", manifest.format));
    report.push_str(&format!(
        "Arrangement status: `{}`.\n\n",
        arrangement.arrangement_status
    ));
    report.push_str(&format!("Rights status: `{}`.\n\n", manifest.rights_status));
    if let Some(summary) = pattern_analysis {
        report.push_str(&format!(
            "Analyzer status: `{}`. External pattern analysis completed.\n\n",
            manifest.analyzer_status
        ));
        report.push_str("## Pattern Analysis\n\n");
        report.push_str(&format!("- Analyzer: `{}`.\n", summary.analyzer_kind));
        report.push_str(&format!(
            "- Executable: `{}`.\n",
            summary.analyzer_executable
        ));
        report.push_str(&format!("- Input: `{}`.\n", summary.input_path));
        report.push_str(&format!("- Phrase string: `{}`.\n", summary.phrase_string));
        if let Some(cost) = summary.cost {
            report.push_str(&format!("- Cost: `{cost:.2}`.\n"));
        }
        if let Some(match_score) = summary.match_score {
            report.push_str(&format!("- Match score: `{match_score:.2}`.\n"));
        }
        report.push_str(&format!(
            "- Analyzer exit status: `{}`.\n",
            summary.analyzer_exit_status
        ));
        if let Some(warning) = &summary.analyzer_warning {
            report.push_str(&format!("- Analyzer warning: `{}`.\n", warning.trim()));
        }
        report.push_str(&format!(
            "- Output files: `{}`.\n\n",
            summary.output_files.join("`, `")
        ));
    } else {
        report.push_str(&format!(
            "Analyzer status: `{}`. Pattern analysis is not run by v1.\n\n",
            manifest.analyzer_status
        ));
    }
    report.push_str("## Sources\n\n");
    for source in &sources.sources {
        report.push_str(&format!(
            "- `{}`: `{}` at `{}`.\n",
            source.source_id, source.observed_type, source.path
        ));
        for detected in source.detected_files.iter().filter(|file| file.present) {
            report.push_str(&format!(
                "- Detected `{}` with fingerprint `{}`.\n",
                detected.name,
                detected.content_fingerprint.as_deref().unwrap_or("unknown")
            ));
        }
    }
    report.push_str("\n## Rights And Provenance\n\n");
    report.push_str(&rights.publication_warning);
    report.push_str("\n\n");
    for entry in &rights.entries {
        report.push_str(&format!(
            "- `{}` defaults to `{}`. {}\n",
            entry.source_id, entry.rights_status, entry.provenance_note
        ));
    }
    report.push_str("\n## Deferred Work\n\n");
    report.push_str("- Deep MIDI/MusicXML analysis is deferred.\n");
    if pattern_analysis.is_none() {
        report.push_str("- Pattern analysis execution is deferred.\n");
    }
    report.push_str("- Browser UI is deferred.\n");
    let mut file = File::create(path)?;
    file.write_all(report.as_bytes())?;
    Ok(())
}

fn required_bundle_files() -> Vec<String> {
    vec![
        "manifest.json".to_string(),
        "arrangement.json".to_string(),
        "sources.json".to_string(),
        "rights_provenance.json".to_string(),
        "report.md".to_string(),
    ]
}

fn current_timestamp() -> String {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => format!("unix:{}", duration.as_secs()),
        Err(_) => "unix:0".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reassembly_without_analyzer_clears_stale_analysis_artifacts() {
        let root = unique_temp_dir("stale-analysis");
        let source = root.join("source");
        let out = root.join("bundle");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("melody.txt"), "60 4\n").unwrap();
        fs::write(source.join("finalized_chord.txt"), "C:maj [0, 4, 7] 0 4\n").unwrap();
        fs::write(source.join("analyzed_key.txt"), "C:maj\n").unwrap();
        // Simulate a prior analyzed bundle: stale artifacts already on disk.
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("pattern_analysis.json"), "{}\n").unwrap();
        fs::write(out.join("phrases.txt"), "stale\n").unwrap();
        fs::write(out.join("phrases_log.txt"), "stale\n").unwrap();

        assemble_bundle(&BuildOptions::new(&source, &out).with_created_at("test-time")).unwrap();

        let manifest: Manifest = read_json(&out.join("manifest.json")).unwrap();
        assert_eq!(manifest.analyzer_status, ANALYZER_STATUS);
        for stale in ["pattern_analysis.json", "phrases.txt", "phrases_log.txt"] {
            assert!(
                !out.join(stale).exists(),
                "deferred bundle must not carry stale {stale}"
            );
        }
        validate_bundle(&out).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mixed_dsqvival_and_original_markers_classify_as_dsqvival() {
        let root = unique_temp_dir("mixed-markers");
        let source = root.join("source");
        let out = root.join("bundle");
        fs::create_dir_all(&source).unwrap();
        // All six DSQVival files written in place...
        fs::write(source.join("melody.txt"), "60 4\n").unwrap();
        fs::write(source.join("finalized_chord.txt"), "C:maj [0, 4, 7] 0 4\n").unwrap();
        fs::write(source.join("analyzed_key.txt"), "C:maj\n").unwrap();
        fs::write(source.join("tempo.txt"), "120\n").unwrap();
        fs::write(source.join("human_label1.txt"), "A\n").unwrap();
        fs::write(source.join("human_label2.txt"), "A\n").unwrap();
        // ...alongside surviving original POP909 markers.
        fs::write(source.join("beat_audio.txt"), "0.0\n").unwrap();
        fs::write(source.join("beat_midi.txt"), "0.0\n").unwrap();

        assemble_bundle(&BuildOptions::new(&source, &out).with_created_at("test-time")).unwrap();
        let sources: SourcesDocument = read_json(&out.join("sources.json")).unwrap();
        assert_eq!(sources.sources[0].observed_type, "pop909-dsqvival-folder");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn assembles_dsqvival_style_folder_bundle() {
        let root = unique_temp_dir("folder");
        let source = root.join("source");
        let out = root.join("bundle");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("melody.txt"), "60 4\n").unwrap();
        fs::write(source.join("finalized_chord.txt"), "C:maj [0, 4, 7] 0 4\n").unwrap();
        fs::write(source.join("analyzed_key.txt"), "C:maj\n").unwrap();

        assemble_bundle(&BuildOptions::new(&source, &out).with_created_at("test-time")).unwrap();
        validate_bundle(&out).unwrap();

        let manifest: Manifest = read_json(&out.join("manifest.json")).unwrap();
        assert_eq!(manifest.rights_status, DEFAULT_RIGHTS_STATUS);
        assert_eq!(manifest.arrangement_status, ARRANGEMENT_STATUS);

        let sources: SourcesDocument = read_json(&out.join("sources.json")).unwrap();
        assert_eq!(sources.sources[0].observed_type, "pop909-dsqvival-folder");
        assert!(sources.sources[0]
            .detected_files
            .iter()
            .any(|file| file.name == "melody.txt" && file.present));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn assembles_original_pop909_folder_bundle() {
        let root = unique_temp_dir("pop909-original");
        let source = root.join("001");
        let versions = source.join("versions");
        let out = root.join("bundle");
        fs::create_dir_all(&versions).unwrap();
        fs::write(source.join("001.mid"), [0x4d, 0x54, 0x68, 0x64]).unwrap();
        fs::write(source.join("beat_audio.txt"), "0.0\n").unwrap();
        fs::write(source.join("beat_midi.txt"), "0.0\n").unwrap();
        fs::write(source.join("chord_audio.txt"), "0.0\t1.0\tC:maj\n").unwrap();
        fs::write(source.join("chord_midi.txt"), "0.0\t1.0\tC:maj\n").unwrap();
        fs::write(source.join("key_audio.txt"), "0.0\tC:maj\n").unwrap();
        fs::write(versions.join("001-v1.mid"), [0x4d, 0x54, 0x68, 0x64]).unwrap();
        fs::write(versions.join("001-v2.mid"), [0x4d, 0x54, 0x68, 0x64]).unwrap();
        fs::write(versions.join("001-v3.mid"), [0x4d, 0x54, 0x68, 0x64]).unwrap();

        assemble_bundle(&BuildOptions::new(&source, &out).with_created_at("test-time")).unwrap();
        validate_bundle(&out).unwrap();

        let sources: SourcesDocument = read_json(&out.join("sources.json")).unwrap();
        assert_eq!(sources.sources[0].observed_type, "pop909-original-folder");
        assert!(sources.sources[0]
            .detected_files
            .iter()
            .any(|file| file.name == "001.mid" && file.present));
        assert!(sources.sources[0]
            .detected_files
            .iter()
            .any(|file| file.name == "versions/001-v3.mid" && file.present));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn assembles_bundle_with_external_pattern_analyzer() {
        use std::os::unix::fs::PermissionsExt;

        let root = unique_temp_dir("external-pattern");
        let source = root.join("source");
        let out = root.join("bundle");
        let analyzer = root.join("fake-pattern-analyzer");
        write_dsqvival_source(&source);
        fs::write(
            &analyzer,
            "#!/bin/sh\nmkdir -p \"$2\"\nprintf 'i4A4\\ncost 35.80 match_score 14.24\\n' > \"$2/phrases.txt\"\nprintf 'log\\n' > \"$2/phrases_log.txt\"\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&analyzer).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&analyzer, permissions).unwrap();

        assemble_bundle(
            &BuildOptions::new(&source, &out)
                .with_created_at("test-time")
                .with_pattern_analyzer(Some(analyzer)),
        )
        .unwrap();
        validate_bundle(&out).unwrap();

        let manifest: Manifest = read_json(&out.join("manifest.json")).unwrap();
        assert_eq!(manifest.analyzer_status, EXTERNAL_PATTERN_ANALYZER_STATUS);
        let summary: PatternAnalysisSummary =
            read_json(&out.join("pattern_analysis.json")).unwrap();
        assert_eq!(summary.phrase_string, "i4A4");
        assert_eq!(summary.cost, Some(35.80));
        assert_eq!(summary.match_score, Some(14.24));
        assert_eq!(summary.analyzer_exit_status, "exit:0");
        assert!(summary.analyzer_completed_successfully);
        assert!(summary.analyzer_warning.is_none());
        assert!(out.join("phrases.txt").is_file());
        assert!(out.join("phrases_log.txt").is_file());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn assembles_bundle_when_external_pattern_analyzer_aborts_after_output() {
        use std::os::unix::fs::PermissionsExt;

        let root = unique_temp_dir("external-pattern-warning");
        let source = root.join("source");
        let out = root.join("bundle");
        let analyzer = root.join("fake-pattern-analyzer");
        write_dsqvival_source(&source);
        fs::write(
            &analyzer,
            "#!/bin/sh\nmkdir -p \"$2\"\nprintf 'i4A4\\ncost 35.80 match_score 14.24\\n' > \"$2/phrases.txt\"\nprintf 'log\\n' > \"$2/phrases_log.txt\"\nexit 6\n",
        )
        .unwrap();
        let mut permissions = fs::metadata(&analyzer).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&analyzer, permissions).unwrap();

        assemble_bundle(
            &BuildOptions::new(&source, &out)
                .with_created_at("test-time")
                .with_pattern_analyzer(Some(analyzer)),
        )
        .unwrap();
        validate_bundle(&out).unwrap();

        let manifest: Manifest = read_json(&out.join("manifest.json")).unwrap();
        assert_eq!(
            manifest.analyzer_status,
            EXTERNAL_PATTERN_ANALYZER_WARNING_STATUS
        );
        let summary: PatternAnalysisSummary =
            read_json(&out.join("pattern_analysis.json")).unwrap();
        assert_eq!(summary.phrase_string, "i4A4");
        assert_eq!(summary.analyzer_exit_status, "exit:6");
        assert!(!summary.analyzer_completed_successfully);
        assert!(summary
            .analyzer_warning
            .as_deref()
            .unwrap()
            .contains("wrote usable output"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn external_pattern_analyzer_timeout_fails_without_usable_output() {
        use std::os::unix::fs::PermissionsExt;

        let root = unique_temp_dir("external-pattern-timeout");
        let source = root.join("source");
        let out = root.join("bundle");
        let analyzer = root.join("fake-pattern-analyzer");
        write_dsqvival_source(&source);
        fs::write(&analyzer, "#!/bin/sh\nsleep 2\n").unwrap();
        let mut permissions = fs::metadata(&analyzer).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&analyzer, permissions).unwrap();

        let err = assemble_bundle(
            &BuildOptions::new(&source, &out)
                .with_created_at("test-time")
                .with_pattern_analyzer(Some(analyzer))
                .with_pattern_analyzer_timeout_seconds(Some(1)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("timed out"));
        assert!(err
            .to_string()
            .contains("did not produce usable phrase output"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn assembles_midi_file_bundle_with_deferred_analysis() {
        let root = unique_temp_dir("midi");
        let source = root.join("example.mid");
        let out = root.join("bundle");
        fs::create_dir_all(&root).unwrap();
        fs::write(&source, [0x4d, 0x54, 0x68, 0x64]).unwrap();

        assemble_bundle(&BuildOptions::new(&source, &out).with_created_at("test-time")).unwrap();
        validate_bundle(&out).unwrap();

        let sources: SourcesDocument = read_json(&out.join("sources.json")).unwrap();
        assert_eq!(sources.sources[0].observed_type, "midi-file");
        assert_eq!(sources.sources[0].analysis_status, ANALYZER_STATUS);
        assert!(sources.sources[0]
            .content_fingerprint
            .as_deref()
            .unwrap()
            .starts_with("fnv1a64:"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validation_fails_when_required_file_is_missing() {
        let root = unique_temp_dir("invalid");
        fs::create_dir_all(&root).unwrap();
        let err = validate_bundle(&root).unwrap_err();
        assert!(err.to_string().contains("missing required bundle file"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validation_rejects_official_canonical_claim() {
        let root = unique_temp_dir("canonical");
        let source = root.join("example.musicxml");
        let out = root.join("bundle");
        fs::create_dir_all(&root).unwrap();
        fs::write(&source, "<score-partwise />").unwrap();
        assemble_bundle(&BuildOptions::new(&source, &out).with_created_at("test-time")).unwrap();

        let mut arrangement: ArrangementMetadata =
            read_json(&out.join("arrangement.json")).unwrap();
        let encoded = serde_json::to_value(&arrangement).unwrap();
        assert_eq!(encoded["official_jims_canonical"], false);
        assert!(encoded.get("official_melo_canonical").is_none());
        arrangement.official_melo_canonical = true;
        let encoded = serde_json::to_value(&arrangement).unwrap();
        assert_eq!(encoded["official_jims_canonical"], true);
        assert!(encoded.get("official_melo_canonical").is_none());
        write_json(&out.join("arrangement.json"), &arrangement).unwrap();

        let err = validate_bundle(&out).unwrap_err();
        assert!(err
            .to_string()
            .contains("must not claim MeloPresto-official canonical"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn parses_pattern_analyzer_cost_line() {
        let (cost, match_score) = parse_cost_line("cost 35.80 match_score 14.24");
        assert_eq!(cost, Some(35.80));
        assert_eq!(match_score, Some(14.24));

        let (cost, match_score) = parse_cost_line("not a cost line");
        assert_eq!(cost, None);
        assert_eq!(match_score, None);
    }

    fn unique_temp_dir(name: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        path.push(format!("melo-song-assembler-{name}-{nanos}"));
        path
    }

    fn write_dsqvival_source(source: &Path) {
        fs::create_dir_all(source).unwrap();
        fs::write(source.join("melody.txt"), "60 4\n").unwrap();
        fs::write(source.join("finalized_chord.txt"), "C:maj [0, 4, 7] 0 4\n").unwrap();
        fs::write(source.join("analyzed_key.txt"), "C:maj\n").unwrap();
    }
}
