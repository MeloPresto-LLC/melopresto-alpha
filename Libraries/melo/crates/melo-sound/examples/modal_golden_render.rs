//! Golden render harness for [`ModalEngine`] — offline, no audio device.
//!
//! Sweeps the whole instrument catalog deterministically (every instrument, a
//! fixed note gesture each, through the full 2032 DTf0 -> `string_modes` -> bank
//! -> body -> reverb chain) and prints one stable hash of the rendered audio.
//! This is the gate for the `dt-sound` extraction: moving/splitting the engine
//! must leave this hash bit-identical, so the refactor is proven by diff, no
//! listening required (`CHECK-002` companion).
//!
//! Run: `cargo run -p melo-sound --example modal_golden_render`

use melo_sound::ModalEngine;

const LIB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../Sounds/library");

/// Reads the library directory (file-name order, `.json` / `.melosound` only) and builds the engine from the parsed text.
fn load_library(lib_dir: impl AsRef<std::path::Path>) -> ModalEngine {
    let dir = lib_dir.as_ref();
    let files = |sub: &str, ext: &str| -> Vec<std::path::PathBuf> {
        let mut paths: Vec<_> = std::fs::read_dir(dir.join(sub))
            .expect("read library subdirectory")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
            .collect();
        paths.sort();
        paths
    };
    let text = |p: &std::path::PathBuf| std::fs::read_to_string(p).expect("read library file");
    let temperaments = files("temperaments", "json")
        .iter()
        .map(|p| melo_sound::read_temperament_str(&text(p)).expect("temperament"))
        .collect();
    let bodies = files("bodies", "json")
        .iter()
        .map(|p| melo_sound::read_body_str(&text(p)).expect("body"))
        .collect();
    let sounds = files("sounds", "melosound")
        .iter()
        .map(|p| melo_sound::read_melo_sound_str(&text(p)).expect("sound"))
        .collect();
    ModalEngine::from_parts(temperaments, bodies, sounds).expect("library loads")
}

fn fnv1a(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn main() {
    let mut engine = load_library(LIB);
    engine.set_master(1.0).expect("unity master is in range");

    // Stable, complete sweep: instruments() is sorted, so the order is fixed.
    let names: Vec<String> = engine.instruments().to_vec();
    let notes: [u16; 4] = [40, 50, 57, 62];

    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut total: usize = 0;
    let mut left = vec![0.0f32; 1024];
    let mut right = vec![0.0f32; 1024];

    let fold = |h: &mut u64, total: &mut usize, l: &[f32], r: &[f32]| {
        for s in l.iter().chain(r.iter()) {
            fnv1a(h, &s.to_bits().to_le_bytes());
        }
        *total += l.len() + r.len();
    };

    for name in &names {
        engine.set_instrument(name);
        for &n in &notes {
            let _ = engine.note_on_2032(n, 0.9);
            for _ in 0..3 {
                engine.render(&mut left, &mut right);
                fold(&mut h, &mut total, &left, &right);
            }
            let _ = engine.note_off_2032(n);
        }
        // decay tail with all notes released
        for _ in 0..4 {
            engine.render(&mut left, &mut right);
            fold(&mut h, &mut total, &left, &right);
        }
    }

    println!("instruments={}", names.len());
    println!("samples={total}");
    println!("golden_fnv1a=0x{h:016x}");
}
