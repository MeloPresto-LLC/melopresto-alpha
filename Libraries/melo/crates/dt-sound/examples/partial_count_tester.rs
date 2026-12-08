// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! PartialCountTester measures modal DSP cost by loaded partial count.
//!
//! This is the engine crate's own benchmark (`KERN-015`): it times engine
//! internals, so it calls them directly and stays with the crate.
//!
//! Usage:
//! - Host smoke: `cargo run -p dt-sound --example partial_count_tester -- --selftest --quick`
//! - Full host run: `cargo run -p dt-sound --example partial_count_tester --release -- --full --csv partial_count_tester.csv`
//! - Android runner: from the repository root, `bash tools/run_partial_count_bench.sh`.

use dt_sound::{GlobalRender, ModalCore};
use dt_synth::{Bank, ModalVoice, ResonatorMode, VoiceParams};
use std::env;
use std::fs::File;
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::process;
use std::time::Instant;

const SR: f32 = 48_000.0;
const DEFAULT_BLOCKS: &[usize] = &[512, 480];
const DERATE_A7: f64 = 4.0;
const SINE_LEN: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scenario {
    S1,
    S2,
    S3,
    S4,
    S5,
    S6,
    S7,
    S8,
}

impl Scenario {
    fn all() -> [Self; 8] {
        [
            Self::S1,
            Self::S2,
            Self::S3,
            Self::S4,
            Self::S5,
            Self::S6,
            Self::S7,
            Self::S8,
        ]
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "S1" | "s1" => Some(Self::S1),
            "S2" | "s2" => Some(Self::S2),
            "S3" | "s3" => Some(Self::S3),
            "S4" | "s4" => Some(Self::S4),
            "S5" | "s5" => Some(Self::S5),
            "S6" | "s6" => Some(Self::S6),
            "S7" | "s7" => Some(Self::S7),
            "S8" | "s8" => Some(Self::S8),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::S1 => "S1",
            Self::S2 => "S2",
            Self::S3 => "S3",
            Self::S4 => "S4",
            Self::S5 => "S5",
            Self::S6 => "S6",
            Self::S7 => "S7",
            Self::S8 => "S8",
        }
    }
}

#[derive(Debug)]
struct Config {
    quick: bool,
    full: bool,
    selftest: bool,
    csv: Option<String>,
    scenario: Option<Scenario>,
    block: Option<usize>,
}

#[derive(Clone, Debug)]
struct Row {
    scenario: &'static str,
    label: String,
    block_frames: usize,
    modes: usize,
    voices: usize,
    warmup_blocks: usize,
    timed_blocks: usize,
    repeats: usize,
    min_ns_per_block: f64,
    median_ns_per_block: f64,
    p90_ns_per_block: f64,
    ns_per_mode_sample: f64,
    realtime_core_pct: f64,
    projected_a7_core_pct: f64,
    derate_a7: f64,
    checksum: f64,
}

fn main() {
    let config = parse_args().unwrap_or_else(|err| {
        eprintln!("{err}");
        process::exit(2);
    });
    let rows = run(&config);
    if config.selftest {
        selftest(&rows).unwrap_or_else(|err| {
            eprintln!("selftest failed: {err}");
            process::exit(1);
        });
    }
    print_table(&rows);
    if let Some(path) = &config.csv {
        write_csv(path, &rows).unwrap_or_else(|err| {
            eprintln!("failed to write {path}: {err}");
            process::exit(1);
        });
    }
}

fn parse_args() -> Result<Config, String> {
    let mut config = Config {
        quick: false,
        full: false,
        selftest: false,
        csv: None,
        scenario: None,
        block: None,
    };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--quick" => config.quick = true,
            "--full" => config.full = true,
            "--selftest" => config.selftest = true,
            "--csv" => {
                config.csv = Some(args.next().ok_or("--csv requires a path")?);
            }
            "--scenario" => {
                let raw = args.next().ok_or("--scenario requires S1..S8")?;
                config.scenario = Some(Scenario::parse(&raw).ok_or("unknown scenario")?);
            }
            "--block" => {
                let raw = args.next().ok_or("--block requires a frame count")?;
                config.block = Some(raw.parse().map_err(|_| "invalid --block value")?);
            }
            "--help" | "-h" => {
                println!("partial_count_tester [--quick|--full] [--selftest] [--csv PATH] [--scenario S1..S8] [--block FRAMES]");
                process::exit(0);
            }
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    if !config.quick && !config.full {
        config.quick = true;
    }
    Ok(config)
}

fn run(config: &Config) -> Vec<Row> {
    let mut rows = Vec::new();
    let scenarios: Vec<_> = match config.scenario {
        Some(s) => vec![s],
        None => Scenario::all().to_vec(),
    };
    let blocks: Vec<_> = match config.block {
        Some(b) => vec![b],
        None => DEFAULT_BLOCKS.to_vec(),
    };
    for block in blocks {
        for scenario in &scenarios {
            match scenario {
                Scenario::S1 => bench_s1(config, block, &mut rows),
                Scenario::S2 => bench_s2(config, block, &mut rows),
                Scenario::S3 => bench_voice(config, block, Scenario::S3, 0, false, &mut rows),
                Scenario::S4 => bench_voice(config, block, Scenario::S4, 1, false, &mut rows),
                Scenario::S5 => {
                    bench_voice(config, block, Scenario::S5, 0, true, &mut rows);
                    bench_voice(config, block, Scenario::S5, 1, true, &mut rows);
                }
                Scenario::S6 => bench_engine(config, block, &mut rows),
                Scenario::S7 => bench_note_on(config, block, &mut rows),
                Scenario::S8 => bench_retune(config, block, &mut rows),
            }
        }
    }
    rows
}

fn timing_shape(config: &Config, scenario: Scenario) -> (usize, usize, usize) {
    if config.quick || config.selftest {
        match scenario {
            Scenario::S7 | Scenario::S8 => (1, 64, 9),
            _ => (2, 128, 9),
        }
    } else {
        match scenario {
            Scenario::S7 | Scenario::S8 => (3, 256, 31),
            _ => (3, 256, 31),
        }
    }
}

fn bench_s1(config: &Config, block: usize, rows: &mut Vec<Row>) {
    let counts = if config.quick {
        &[16, 64][..]
    } else {
        &[9, 16, 24, 32, 41, 48, 64, 96, 123][..]
    };
    for &n in counts {
        rows.push(match n {
            9 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            16 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            24 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            32 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            41 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            48 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            64 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            96 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            123 => bench_bank::<128>(Scenario::S1, "Bank<128>", n, block, config),
            _ => unreachable!(),
        });
    }
}

fn bench_s2(config: &Config, block: usize, rows: &mut Vec<Row>) {
    rows.push(bench_bank::<41>(
        Scenario::S2,
        "Bank<41>",
        41,
        block,
        config,
    ));
    rows.push(bench_bank::<64>(
        Scenario::S2,
        "Bank<64>",
        41,
        block,
        config,
    ));
    rows.push(bench_bank::<128>(
        Scenario::S2,
        "Bank<128>",
        41,
        block,
        config,
    ));
}

fn bench_bank<const N: usize>(
    scenario: Scenario,
    label: &str,
    modes: usize,
    block: usize,
    config: &Config,
) -> Row {
    let (warmup_blocks, timed_blocks, repeats) = timing_shape(config, scenario);
    let source_modes = modes_for(modes);
    let mut samples = Vec::with_capacity(repeats);
    let mut checksum = 0.0f64;
    for repeat in 0..repeats {
        let mut bank: Bank<N> = Bank::new();
        bank.load(&source_modes, SR);
        for b in 0..warmup_blocks {
            checksum += run_bank_block(&mut bank, block, repeat, b);
        }
        let start = Instant::now();
        let mut local = 0.0;
        for b in 0..timed_blocks {
            local += run_bank_block(&mut bank, block, repeat, b + warmup_blocks);
        }
        black_box(local);
        checksum += local;
        samples.push(start.elapsed().as_nanos() as f64 / timed_blocks as f64);
    }
    make_row(
        scenario,
        format!("{label} loaded={modes}"),
        block,
        modes,
        1,
        warmup_blocks,
        timed_blocks,
        repeats,
        samples,
        checksum,
    )
}

fn run_bank_block<const N: usize>(
    bank: &mut Bank<N>,
    block: usize,
    repeat: usize,
    block_idx: usize,
) -> f64 {
    let mut acc = 0.0f64;
    for i in 0..block {
        let x = input_sample(repeat, block_idx, i);
        acc += black_box(bank.tick(black_box(x))) as f64;
    }
    acc
}

fn bench_voice(
    config: &Config,
    block: usize,
    scenario: Scenario,
    exciter: u8,
    vibrato: bool,
    rows: &mut Vec<Row>,
) {
    let counts = if config.quick {
        &[16, 41][..]
    } else {
        &[9, 16, 24, 32, 41][..]
    };
    for &n in counts {
        rows.push(bench_voice_one(
            config, block, scenario, n, exciter, vibrato,
        ));
    }
}

fn bench_voice_one(
    config: &Config,
    block: usize,
    scenario: Scenario,
    modes: usize,
    exciter: u8,
    vibrato: bool,
) -> Row {
    let (warmup_blocks, timed_blocks, repeats) = timing_shape(config, scenario);
    let source_modes = modes_for(modes);
    let params = voice_params(exciter, vibrato);
    let sine = sine_table();
    let mut samples = Vec::with_capacity(repeats);
    let mut checksum = 0.0f64;
    for repeat in 0..repeats {
        let mut voice = ModalVoice::new();
        voice.start(&source_modes, &params, SR, 0.85);
        for b in 0..warmup_blocks {
            checksum += run_voice_block(&mut voice, &sine, block, repeat, b);
        }
        let start = Instant::now();
        let mut local = 0.0;
        for b in 0..timed_blocks {
            local += run_voice_block(&mut voice, &sine, block, repeat, b + warmup_blocks);
        }
        black_box(local);
        checksum += local;
        samples.push(start.elapsed().as_nanos() as f64 / timed_blocks as f64);
    }
    make_row(
        scenario,
        format!(
            "ModalVoice exciter={} vibrato={} loaded={modes}",
            exciter,
            if vibrato { "on" } else { "off" }
        ),
        block,
        modes,
        1,
        warmup_blocks,
        timed_blocks,
        repeats,
        samples,
        checksum,
    )
}

fn run_voice_block(
    voice: &mut ModalVoice,
    sine: &[f32],
    block: usize,
    repeat: usize,
    block_idx: usize,
) -> f64 {
    let mut acc = 0.0f64;
    for i in 0..block {
        voice.set_input(input_sample(repeat, block_idx, i));
        let lfo = ((i + block_idx * block) as f32 * 0.001).sin();
        acc += black_box(voice.tick(black_box(lfo), black_box(sine))) as f64;
    }
    acc
}

fn bench_engine(config: &Config, block: usize, rows: &mut Vec<Row>) {
    let points = if config.quick {
        &[(0, 0), (3, 9), (8, 41)][..]
    } else {
        &[
            (0, 0),
            (3, 9),
            (6, 16),
            (8, 24),
            (8, 32),
            (4, 41),
            (8, 41),
            (16, 41),
        ][..]
    };
    for &(voices, modes) in points {
        rows.push(bench_engine_one(config, block, voices, modes));
    }
}

fn bench_engine_one(config: &Config, block: usize, voices: usize, modes: usize) -> Row {
    let (warmup_blocks, timed_blocks, repeats) = timing_shape(config, Scenario::S6);
    let source_modes = modes_for(modes.max(1));
    let body_modes = modes_for(30);
    let params = voice_params(0, false);
    let global = GlobalRender {
        volume: 0.75,
        reverb_mix: 0.25,
        body_direct: 0.5,
        body_wet: 0.5,
        vib_speed_hz: 5.0,
        tremolo_depth: 0.0,
        tremolo_speed_hz: 4.0,
        room_size: 0.5,
        damping: 0.4,
    };
    let mut input = vec![0.0f32; block];
    let mut left = vec![0.0f32; block];
    let mut right = vec![0.0f32; block];
    let mut samples = Vec::with_capacity(repeats);
    let mut checksum = 0.0f64;
    for repeat in 0..repeats {
        let mut core = ModalCore::new(SR);
        core.load_body(&body_modes);
        for id in 0..voices {
            core.start_voice(
                id as u64 + 1,
                110.0 + id as f32 * 13.0,
                &source_modes,
                &params,
                0.7,
            );
        }
        for b in 0..warmup_blocks {
            fill_input(&mut input, repeat, b);
            core.render(&input, &mut left, &mut right, &global);
            checksum += stereo_checksum(&left, &right);
        }
        let start = Instant::now();
        let mut local = 0.0;
        for b in 0..timed_blocks {
            fill_input(&mut input, repeat, b + warmup_blocks);
            core.render(&input, &mut left, &mut right, &global);
            local += stereo_checksum(&left, &right);
        }
        black_box(local);
        checksum += local;
        samples.push(start.elapsed().as_nanos() as f64 / timed_blocks as f64);
    }
    make_row(
        Scenario::S6,
        format!("ModalCore voices={voices} loaded={modes}"),
        block,
        modes,
        voices,
        warmup_blocks,
        timed_blocks,
        repeats,
        samples,
        checksum,
    )
}

fn bench_note_on(config: &Config, block: usize, rows: &mut Vec<Row>) {
    for &(modes, count) in &[(9, 1), (41, 1), (9, 8), (41, 8)] {
        rows.push(bench_note_on_one(config, block, modes, count));
    }
}

fn bench_note_on_one(config: &Config, block: usize, modes: usize, count: usize) -> Row {
    let (_, timed_blocks, repeats) = timing_shape(config, Scenario::S7);
    let source_modes = modes_for(modes);
    let params = voice_params(0, false);
    let sine = sine_table();
    let mut samples = Vec::with_capacity(repeats);
    let mut checksum = 0.0f64;
    for repeat in 0..repeats {
        let start = Instant::now();
        let mut local = 0.0;
        for iter in 0..timed_blocks {
            let mut voices = Vec::with_capacity(count);
            for i in 0..count {
                let mut voice = ModalVoice::new();
                voice.start(&source_modes, &params, SR, 0.6 + i as f32 * 0.01);
                let y0 = black_box(voice.tick(0.0, &sine)) as f64;
                let y1 = black_box(voice.tick(0.1, &sine)) as f64;
                local += y0 + y1 + source_modes.len() as f64 * 0.000_001;
                voices.push(voice);
            }
            black_box(&voices);
            local += iter as f64 * 0.0 + repeat as f64 * 0.0;
        }
        black_box(local);
        checksum += local;
        samples.push(start.elapsed().as_nanos() as f64 / timed_blocks as f64);
    }
    make_row(
        Scenario::S7,
        format!("ModalVoice::start loaded={modes} count={count}"),
        block,
        modes,
        count,
        0,
        timed_blocks,
        repeats,
        samples,
        checksum,
    )
}

fn bench_retune(config: &Config, block: usize, rows: &mut Vec<Row>) {
    for &modes in if config.quick {
        &[9, 41][..]
    } else {
        &[9, 41, 96][..]
    } {
        rows.push(bench_retune_one(config, block, modes));
    }
}

fn bench_retune_one(config: &Config, block: usize, modes: usize) -> Row {
    let (_, timed_blocks, repeats) = timing_shape(config, Scenario::S8);
    let source_modes = modes_for(modes);
    let mut samples = Vec::with_capacity(repeats);
    let mut checksum = 0.0f64;
    for repeat in 0..repeats {
        let mut bank: Bank<128> = Bank::new();
        bank.load(&source_modes, SR);
        let start = Instant::now();
        let mut local = 0.0;
        for i in 0..timed_blocks {
            let mult = 1.0 + ((i + repeat) as f32 * 0.000_031).sin() * 0.003;
            bank.retune(black_box(mult));
            local += bank.tick(input_sample(repeat, i, 0)) as f64;
        }
        black_box(local);
        checksum += local;
        samples.push(start.elapsed().as_nanos() as f64 / timed_blocks as f64);
    }
    make_row(
        Scenario::S8,
        format!("Bank<128>::retune loaded={modes}"),
        block,
        modes,
        1,
        0,
        timed_blocks,
        repeats,
        samples,
        checksum,
    )
}

fn make_row(
    scenario: Scenario,
    label: String,
    block_frames: usize,
    modes: usize,
    voices: usize,
    warmup_blocks: usize,
    timed_blocks: usize,
    repeats: usize,
    mut samples: Vec<f64>,
    checksum: f64,
) -> Row {
    samples.sort_by(|a, b| a.total_cmp(b));
    let min = samples[0];
    let median = samples[samples.len() / 2];
    let p90 = samples[((samples.len() - 1) * 90) / 100];
    let mode_samples = if modes == 0 {
        0.0
    } else {
        modes as f64 * block_frames as f64 * voices.max(1) as f64
    };
    let ns_per_mode_sample = if mode_samples == 0.0 {
        0.0
    } else {
        median / mode_samples
    };
    let realtime_budget_ns = block_frames as f64 / SR as f64 * 1_000_000_000.0;
    let realtime_core_pct = median / realtime_budget_ns * 100.0;
    Row {
        scenario: scenario.name(),
        label,
        block_frames,
        modes,
        voices,
        warmup_blocks,
        timed_blocks,
        repeats,
        min_ns_per_block: min,
        median_ns_per_block: median,
        p90_ns_per_block: p90,
        ns_per_mode_sample,
        realtime_core_pct,
        projected_a7_core_pct: realtime_core_pct * DERATE_A7,
        derate_a7: DERATE_A7,
        checksum,
    }
}

fn selftest(rows: &[Row]) -> Result<(), String> {
    let s1_16 = find_row(rows, "S1", 512, 16).or_else(|| find_row(rows, "S1", 480, 16));
    let s1_64 = find_row(rows, "S1", 512, 64).or_else(|| find_row(rows, "S1", 480, 64));
    if let (Some(a), Some(b)) = (s1_16, s1_64) {
        if b.median_ns_per_block <= a.median_ns_per_block {
            return Err(format!(
                "S1 monotonicity failed: 64 modes median {:.1} <= 16 modes median {:.1}",
                b.median_ns_per_block, a.median_ns_per_block
            ));
        }
    }
    for row in rows {
        if row.modes > 0 && row.checksum.abs() <= f64::EPSILON {
            return Err(format!("silent checksum in {} {}", row.scenario, row.label));
        }
    }
    let s2: Vec<&Row> = rows
        .iter()
        .filter(|r| r.scenario == "S2" && r.block_frames == rows[0].block_frames)
        .collect();
    if s2.len() >= 3 {
        let min = s2
            .iter()
            .map(|r| r.median_ns_per_block)
            .fold(f64::INFINITY, f64::min);
        let max = s2
            .iter()
            .map(|r| r.median_ns_per_block)
            .fold(f64::NEG_INFINITY, f64::max);
        if min > 0.0 && (max - min) / min > 0.25 {
            eprintln!(
                "selftest warning: S2 capacity spread exceeded 25%: min {min:.1}, max {max:.1}; preserving as measured capacity/codegen anomaly"
            );
        }
    }
    Ok(())
}

fn find_row<'a>(rows: &'a [Row], scenario: &str, block: usize, modes: usize) -> Option<&'a Row> {
    rows.iter()
        .find(|r| r.scenario == scenario && r.block_frames == block && r.modes == modes)
}

fn modes_for(n: usize) -> Vec<ResonatorMode> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let partial = i + 1;
        let freq = 82.41 * partial as f32 * (1.0 + ((i % 7) as f32 - 3.0) * 0.0007);
        out.push(ResonatorMode {
            freq_hz: freq.min(SR * 0.45),
            gain: 1.0 / (partial as f32).sqrt(),
            rate_hz: 2.0 + i as f32 * 0.17,
            osc_amp: 2.0 / partial as f32,
            ..ResonatorMode::silent()
        });
    }
    out
}

fn voice_params(exciter: u8, vibrato: bool) -> VoiceParams {
    VoiceParams {
        exciter,
        impact_hardness: 50.0,
        cont_fade: if exciter == 1 { 80.0 } else { 0.0 },
        noise_cf: 600.0,
        noise_q: 2.0,
        mic: 1.0,
        bow_adsr: [3.0, 80.0, 90.0, 120.0],
        noise_adsr: [4.0, 90.0, 80.0, 100.0],
        note_off_decay: 10.0,
        vib_amount: if vibrato { 0.01 } else { 0.0 },
        vib_attack_ms: if vibrato { 10.0 } else { 0.0 },
    }
}

fn sine_table() -> Vec<f32> {
    (0..SINE_LEN)
        .map(|i| (std::f32::consts::TAU * i as f32 / SINE_LEN as f32).sin())
        .collect()
}

fn input_sample(repeat: usize, block_idx: usize, i: usize) -> f32 {
    let x = (repeat as u32)
        .wrapping_mul(1_664_525)
        .wrapping_add(block_idx as u32)
        .wrapping_mul(1_013_904_223)
        .wrapping_add(i as u32);
    let v = x ^ (x << 13) ^ (x >> 17) ^ (x << 5);
    (v as f32 / u32::MAX as f32 - 0.5) * 0.2
}

fn fill_input(input: &mut [f32], repeat: usize, block_idx: usize) {
    for (i, sample) in input.iter_mut().enumerate() {
        *sample = input_sample(repeat, block_idx, i);
    }
}

fn stereo_checksum(left: &[f32], right: &[f32]) -> f64 {
    let mut acc = 0.0f64;
    for (l, r) in left.iter().zip(right.iter()) {
        acc += *l as f64 * 0.73 + *r as f64 * 0.27;
    }
    acc
}

fn print_table(rows: &[Row]) {
    println!("DERATE_A7={DERATE_A7:.2} projection guess; host/device measurements remain authoritative only for the measured device.");
    println!(
        "{:<3} {:<42} {:>5} {:>5} {:>6} {:>12} {:>12} {:>9} {:>12}",
        "scn", "label", "blk", "modes", "voices", "median ns", "p90 ns", "%core", "checksum"
    );
    for row in rows {
        println!(
            "{:<3} {:<42} {:>5} {:>5} {:>6} {:>12.1} {:>12.1} {:>9.4} {:>12.5}",
            row.scenario,
            trim_label(&row.label),
            row.block_frames,
            row.modes,
            row.voices,
            row.median_ns_per_block,
            row.p90_ns_per_block,
            row.realtime_core_pct,
            row.checksum
        );
    }
}

fn trim_label(label: &str) -> String {
    if label.len() <= 42 {
        label.to_string()
    } else {
        format!("{}...", &label[..39])
    }
}

fn write_csv(path: &str, rows: &[Row]) -> std::io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    writeln!(
        w,
        "scenario,label,block_frames,modes,voices,warmup_blocks,timed_blocks,repeats,min_ns_per_block,median_ns_per_block,p90_ns_per_block,ns_per_mode_sample,realtime_core_pct,projected_a7_core_pct,derate_a7,checksum"
    )?;
    for r in rows {
        writeln!(
            w,
            "{},{},{},{},{},{},{},{},{:.3},{:.3},{:.3},{:.9},{:.9},{:.9},{:.3},{:.9}",
            r.scenario,
            csv_escape(&r.label),
            r.block_frames,
            r.modes,
            r.voices,
            r.warmup_blocks,
            r.timed_blocks,
            r.repeats,
            r.min_ns_per_block,
            r.median_ns_per_block,
            r.p90_ns_per_block,
            r.ns_per_mode_sample,
            r.realtime_core_pct,
            r.projected_a7_core_pct,
            r.derate_a7,
            r.checksum
        )?;
    }
    Ok(())
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
