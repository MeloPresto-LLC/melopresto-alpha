// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Debug builds only (the feature `jammer-debug-param-bridge`): a tap of
//! MeloPresto Jammer's output stream, for the measurement of the time from
//! a note event to the moment its first sounding sample is presented.
//!
//! While the tap runs, the audio callback records, without allocating or
//! locking: for each callback, the frames the stream had been written before
//! it, its length, the clock at its entry and exit, and the stream's own
//! timestamp (a frame position and the CLOCK_MONOTONIC time at which that frame
//! was presented); for each note command it takes from the queue, the note,
//! the time the app stamped on it and the callback it was taken in; and the
//! left channel it rendered. A writer thread moves both to two files:
//! `<stem>.events` (records of eight little-endian 64-bit words) and
//! `<stem>.f32` (32-bit floats, one per frame, callback after callback).
//! A release build has no feature and therefore none of this.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

/// A callback: frames written before it, frames, entry clock, timestamp
/// position (-1 when the stream gave none), timestamp time, exit clock, underruns.
pub(crate) const KIND_CALLBACK: u64 = 1;
/// A Note On taken from the queue: note, stamp, clock when taken, frames
/// written before the callback it was taken in, whether a hosted synthesizer played.
pub(crate) const KIND_NOTE_ON: u64 = 2;
/// A Note Off taken from the queue, laid out as a Note On.
pub(crate) const KIND_NOTE_OFF: u64 = 3;
/// What the stream was granted: performance mode, sharing mode, sample rate,
/// buffer size, buffer capacity, burst, audio API (all in Oboe's numbering).
pub(crate) const KIND_STREAM: u64 = 4;

/// The hosted synthesizer's frames a callback played: the position of the
/// first in the ring's count, how many, how many it lacked, how many stayed
/// queued, and the frames written to the stream before the callback.
pub(crate) const KIND_HOSTED_FRAMES: u64 = 5;

pub(crate) const RECORD_WORDS: usize = 8;
const RECORDS: usize = 1 << 14;
const SAMPLES: usize = 1 << 19;
const WRITER_PERIOD: Duration = Duration::from_millis(5);

struct Tap {
    enabled: AtomicBool,
    stream_told: AtomicBool,
    records: Box<[AtomicU64]>,
    record_head: AtomicUsize,
    record_tail: AtomicUsize,
    samples: Box<[AtomicU32]>,
    sample_head: AtomicUsize,
    sample_tail: AtomicUsize,
    dropped_records: AtomicU64,
    dropped_samples: AtomicU64,
    /// Frames written to the stream before the callback now running.
    callback_frame: AtomicI64,
    writer: Mutex<Option<JoinHandle<std::io::Result<()>>>>,
}

fn tap() -> &'static Tap {
    static TAP: OnceLock<Tap> = OnceLock::new();
    TAP.get_or_init(|| Tap {
        enabled: AtomicBool::new(false),
        stream_told: AtomicBool::new(false),
        records: (0..RECORDS * RECORD_WORDS).map(|_| AtomicU64::new(0)).collect(),
        record_head: AtomicUsize::new(0),
        record_tail: AtomicUsize::new(0),
        samples: (0..SAMPLES).map(|_| AtomicU32::new(0)).collect(),
        sample_head: AtomicUsize::new(0),
        sample_tail: AtomicUsize::new(0),
        dropped_records: AtomicU64::new(0),
        dropped_samples: AtomicU64::new(0),
        callback_frame: AtomicI64::new(-1),
        writer: Mutex::new(None),
    })
}

/// The CLOCK_MONOTONIC time in nanoseconds: the clock of Java's
/// `System.nanoTime()` and of the stream's timestamps on Android.
#[cfg(target_os = "android")]
pub(crate) fn now_ns() -> i64 {
    #[repr(C)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }
    extern "C" {
        fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    }
    let mut time = Timespec { tv_sec: 0, tv_nsec: 0 };
    // CLOCK_MONOTONIC is 1 on Linux and Android.
    if unsafe { clock_gettime(1, &mut time) } != 0 {
        return -1;
    }
    time.tv_sec * 1_000_000_000 + time.tv_nsec
}

/// Off Android (the host tests) a monotonic clock from the first call.
#[cfg(not(target_os = "android"))]
pub(crate) fn now_ns() -> i64 {
    static ORIGIN: OnceLock<std::time::Instant> = OnceLock::new();
    ORIGIN.get_or_init(std::time::Instant::now).elapsed().as_nanos() as i64
}

/// Whether the tap runs. One load; the audio callback asks it first.
///
/// The tap's rings have one producer: on a device, the output stream's
/// callback, the only thread that records. This crate's test binary is not a
/// device: many tests render on many threads at once and share this one tap.
/// There, only the thread that started the tap records, so that a test's run
/// holds its own records and loses none to another thread's push.
pub(crate) fn enabled() -> bool {
    #[cfg(test)]
    if !STARTED_ON_THIS_THREAD.with(std::cell::Cell::get) {
        return false;
    }
    tap().enabled.load(Ordering::Acquire)
}

#[cfg(test)]
thread_local! {
    /// Whether this thread started the tap that runs; see [`enabled`].
    static STARTED_ON_THIS_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn push_record(words: [u64; RECORD_WORDS]) {
    let tap = tap();
    let tail = tap.record_tail.load(Ordering::Relaxed);
    if tail.wrapping_sub(tap.record_head.load(Ordering::Acquire)) >= RECORDS {
        tap.dropped_records.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let at = (tail % RECORDS) * RECORD_WORDS;
    for (offset, word) in words.iter().enumerate() {
        tap.records[at + offset].store(*word, Ordering::Relaxed);
    }
    tap.record_tail.store(tail.wrapping_add(1), Ordering::Release);
}

/// Records what the stream was granted, once per run of the tap.
pub(crate) fn stream_facts(facts: [i64; RECORD_WORDS - 1]) {
    if !enabled() || tap().stream_told.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut words = [KIND_STREAM; RECORD_WORDS];
    for (index, fact) in facts.iter().enumerate() {
        words[index + 1] = *fact as u64;
    }
    push_record(words);
}

/// Called at the entry of an audio callback, before anything is rendered.
pub(crate) fn callback_begins(frames_written: i64) {
    tap().callback_frame.store(frames_written, Ordering::Relaxed);
}

/// Records a note command as the audio thread takes it from the queue.
pub(crate) fn note(kind: u64, note: u16, captured_ns: u64, hosted: bool) {
    if !enabled() {
        return;
    }
    let frame = tap().callback_frame.load(Ordering::Relaxed);
    push_record([kind, u64::from(note), captured_ns, now_ns() as u64, frame as u64, u64::from(hosted), 0, 0]);
}

/// Records which of the hosted synthesizer's frames a callback played.
pub(crate) fn hosted_frames(first: u64, popped: usize, starved: usize, queued: u64) {
    if !enabled() {
        return;
    }
    let frame = tap().callback_frame.load(Ordering::Relaxed);
    push_record([KIND_HOSTED_FRAMES, first, popped as u64, starved as u64, queued, frame as u64, 0, 0]);
}

/// Records a finished callback: its stamps and the left channel it rendered.
/// A callback whose samples do not fit is recorded with its frame count
/// negated and no samples, so the reader knows the gap.
pub(crate) fn callback_ends(
    frames_written: i64,
    entry_ns: i64,
    timestamp: Option<(i64, i64)>,
    underruns: i64,
    left: impl ExactSizeIterator<Item = f32>,
) {
    if !enabled() {
        return;
    }
    let tap = tap();
    let frames = left.len();
    let tail = tap.sample_tail.load(Ordering::Relaxed);
    let fits = SAMPLES - tail.wrapping_sub(tap.sample_head.load(Ordering::Acquire)) >= frames;
    if fits {
        for (offset, sample) in left.enumerate() {
            tap.samples[(tail + offset) % SAMPLES].store(sample.to_bits(), Ordering::Relaxed);
        }
        tap.sample_tail.store(tail.wrapping_add(frames), Ordering::Release);
    } else {
        tap.dropped_samples.fetch_add(frames as u64, Ordering::Relaxed);
    }
    let (position, presented) = timestamp.unwrap_or((-1, -1));
    let counted = if fits { frames as i64 } else { -(frames as i64) };
    push_record([
        KIND_CALLBACK,
        frames_written as u64,
        counted as u64,
        entry_ns as u64,
        position as u64,
        presented as u64,
        now_ns() as u64,
        underruns as u64,
    ]);
}

fn drain(out_events: &mut impl Write, out_samples: &mut impl Write) -> std::io::Result<()> {
    let tap = tap();
    let head = tap.record_head.load(Ordering::Relaxed);
    let tail = tap.record_tail.load(Ordering::Acquire);
    let mut at = head;
    while at != tail {
        let base = (at % RECORDS) * RECORD_WORDS;
        for offset in 0..RECORD_WORDS {
            out_events.write_all(&tap.records[base + offset].load(Ordering::Relaxed).to_le_bytes())?;
        }
        at = at.wrapping_add(1);
    }
    tap.record_head.store(tail, Ordering::Release);
    let head = tap.sample_head.load(Ordering::Relaxed);
    let tail = tap.sample_tail.load(Ordering::Acquire);
    let mut at = head;
    while at != tail {
        out_samples.write_all(&tap.samples[at % SAMPLES].load(Ordering::Relaxed).to_le_bytes())?;
        at = at.wrapping_add(1);
    }
    tap.sample_head.store(tail, Ordering::Release);
    Ok(())
}

/// Starts the tap, writing `<stem>.events` and `<stem>.f32`. Refused while it runs.
pub(crate) fn start(stem: &str) -> Result<(), String> {
    let tap = tap();
    let mut writer = tap.writer.lock().map_err(|_| "the tap's lock is poisoned".to_string())?;
    if writer.is_some() || tap.enabled.load(Ordering::Acquire) {
        return Err("the latency tap already runs".into());
    }
    let mut events = BufWriter::new(File::create(format!("{stem}.events")).map_err(|error| error.to_string())?);
    let mut samples = BufWriter::new(File::create(format!("{stem}.f32")).map_err(|error| error.to_string())?);
    // Nothing is pushed while the tap is off: whatever is left is dropped.
    tap.record_head.store(tap.record_tail.load(Ordering::Acquire), Ordering::Release);
    tap.sample_head.store(tap.sample_tail.load(Ordering::Acquire), Ordering::Release);
    tap.dropped_records.store(0, Ordering::Relaxed);
    tap.dropped_samples.store(0, Ordering::Relaxed);
    tap.stream_told.store(false, Ordering::Release);
    tap.enabled.store(true, Ordering::Release);
    #[cfg(test)]
    STARTED_ON_THIS_THREAD.with(|started| started.set(true));
    *writer = Some(std::thread::spawn(move || {
        while tap.enabled.load(Ordering::Acquire) {
            drain(&mut events, &mut samples)?;
            std::thread::sleep(WRITER_PERIOD);
        }
        // A callback that saw the tap on as it stopped finishes within this wait.
        std::thread::sleep(Duration::from_millis(50));
        drain(&mut events, &mut samples)?;
        events.flush()?;
        samples.flush()
    }));
    Ok(())
}

/// Stops the tap and waits for the files. Returns the records and samples
/// that did not fit, which is zero in a usable run.
pub(crate) fn stop() -> Result<(u64, u64), String> {
    let tap = tap();
    let mut writer = tap.writer.lock().map_err(|_| "the tap's lock is poisoned".to_string())?;
    tap.enabled.store(false, Ordering::Release);
    #[cfg(test)]
    STARTED_ON_THIS_THREAD.with(|started| started.set(false));
    let Some(handle) = writer.take() else {
        return Err("the latency tap does not run".into());
    };
    handle
        .join()
        .map_err(|_| "the tap's writer panicked".to_string())?
        .map_err(|error| error.to_string())?;
    Ok((tap.dropped_records.load(Ordering::Relaxed), tap.dropped_samples.load(Ordering::Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(bytes: &[u8]) -> Vec<[u64; RECORD_WORDS]> {
        bytes
            .chunks_exact(8 * RECORD_WORDS)
            .map(|record| std::array::from_fn(|index| u64::from_le_bytes(record[index * 8..index * 8 + 8].try_into().unwrap())))
            .collect()
    }

    #[test]
    fn a_run_of_the_tap_writes_every_callback_note_and_sample_in_order() {
        let folder = std::env::temp_dir().join(format!("melo-latency-tap-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let stem = folder.join("run").to_string_lossy().into_owned();
        // Nothing is recorded before the start.
        callback_ends(0, 1, None, 0, [9.0f32; 4].into_iter());
        start(&stem).unwrap();
        assert!(start(&stem).is_err(), "a second start is refused while the tap runs");
        // On a device the stream's callback is the tap's one producer. In this test binary other
        // tests render on other threads while the tap runs; these threads stand for them, and
        // nothing they do may reach the run's files or cost it a record.
        let others_done = std::sync::Arc::new(AtomicBool::new(false));
        let others: Vec<_> = (0..4)
            .map(|_| {
                let done = std::sync::Arc::clone(&others_done);
                std::thread::spawn(move || {
                    while !done.load(Ordering::Relaxed) {
                        stream_facts([7; 7]);
                        note(KIND_NOTE_ON, 61, 5_000, false);
                        hosted_frames(792, 324, 41, 0);
                    }
                })
            })
            .collect();
        stream_facts([1, 2, 48_000, 960, 3_840, 96, 1]);
        stream_facts([0; 7]);
        for callback in 0..300i64 {
            callback_begins(callback * 192);
            if callback % 50 == 7 {
                note(KIND_NOTE_ON, 60, 1_000 + callback as u64, false);
                note(KIND_NOTE_OFF, 60, 2_000 + callback as u64, true);
            }
            let left: Vec<f32> = (0..192).map(|frame| (callback * 192 + frame) as f32).collect();
            callback_ends(callback * 192, 10 + callback, Some((callback * 192 - 960, 5 + callback)), 0, left.into_iter());
        }
        others_done.store(true, Ordering::Relaxed);
        for other in others {
            other.join().unwrap();
        }
        assert_eq!(stop().unwrap(), (0, 0));
        assert!(stop().is_err(), "a second stop is refused");
        let records = words(&std::fs::read(format!("{stem}.events")).unwrap());
        let samples: Vec<f32> = std::fs::read(format!("{stem}.f32"))
            .unwrap()
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        assert_eq!(samples.len(), 300 * 192);
        assert!(samples.iter().enumerate().all(|(index, sample)| *sample == index as f32));
        assert_eq!(records.iter().filter(|record| record[0] == KIND_STREAM).count(), 1, "the stream is told once a run");
        assert_eq!(records[0][1..], [1, 2, 48_000, 960, 3_840, 96, 1]);
        let callbacks: Vec<_> = records.iter().filter(|record| record[0] == KIND_CALLBACK).collect();
        assert_eq!(callbacks.len(), 300);
        assert_eq!(callbacks[7][1], 7 * 192);
        assert_eq!(callbacks[7][2], 192);
        assert_eq!(callbacks[7][4] as i64, 7 * 192 - 960);
        assert_eq!(records.len(), 1 + 300 + 12, "the stream, 300 callbacks, 6 notes on and 6 off, and nothing of another thread");
        let ours = |record: &&[u64; RECORD_WORDS]| record[1] == 60 && record[2] >= 1_000;
        let ons: Vec<_> = records.iter().filter(|record| record[0] == KIND_NOTE_ON).filter(ours).collect();
        assert_eq!(ons.len(), 6);
        assert_eq!((ons[0][1], ons[0][2], ons[0][4], ons[0][5]), (60, 1_007, 7 * 192, 0));
        let offs: Vec<_> = records.iter().filter(|record| record[0] == KIND_NOTE_OFF).filter(ours).collect();
        assert_eq!((offs[1][2], offs[1][5]), (2_057, 1));
        // The note record comes before the record of the callback it was taken in.
        let on = records.iter().position(|record| record[0] == KIND_NOTE_ON && ours(&record)).unwrap();
        let next = records[on..].iter().find(|record| record[0] == KIND_CALLBACK).unwrap();
        assert_eq!(next[1], 7 * 192);
        // Once stopped, nothing is recorded.
        callback_ends(0, 1, None, 0, [9.0f32; 4].into_iter());
        assert!(!enabled());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
