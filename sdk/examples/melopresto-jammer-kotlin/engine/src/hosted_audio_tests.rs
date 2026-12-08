// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Tests of the ring that carries a hosted synthesizer's audio to the output stream.

use super::*;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const RATE: u32 = 48_000;

thread_local! {
    /// What a test does between the consumer's loads in `pop_into`: the interleaving point.
    static BETWEEN_LOADS: std::cell::RefCell<Option<Box<dyn FnMut()>>> = std::cell::RefCell::new(None);
}

/// Runs the interleaving a test set, once.
pub(super) fn between_loads() {
    if let Some(mut step) = BETWEEN_LOADS.with(|cell| cell.borrow_mut().take()) {
        step();
    }
}

fn block(start: f32, frames: usize) -> (Vec<f32>, Vec<f32>) {
    ((0..frames).map(|i| start + i as f32).collect(), (0..frames).map(|i| -(start + i as f32)).collect())
}

/// A ring whose stream runs at 48 kHz and whose opening 1 is current.
fn opened() -> (HostedAudioRing, HostedConsumer) {
    let ring = HostedAudioRing::new();
    ring.stream_started(RATE);
    ring.open(1);
    let mut consumer = HostedConsumer::new();
    ring.pop_into(&mut consumer, &mut [(0.0, 0.0); 1]);
    (ring, consumer)
}

#[test]
fn frames_come_out_in_the_order_they_went_in_and_each_push_says_where_it_starts() {
    let (ring, mut consumer) = opened();
    let (left, right) = block(0.0, 300);
    assert_eq!(ring.push(1, RATE, &left, &right), Ok(0));
    let (left, right) = block(300.0, 300);
    assert_eq!(ring.push(1, RATE, &left, &right), Ok(300));
    assert_eq!(ring.queued(), 600);
    let mut out = [(9.0, 9.0); 512];
    let taken = ring.pop_into(&mut consumer, &mut out);
    assert_eq!(taken, PoppedFrames { first: 0, popped: 512, starved: 0 });
    assert!(out.iter().enumerate().all(|(i, frame)| *frame == (i as f32, -(i as f32))));
    assert_eq!(ring.queued(), 88);
}

#[test]
fn a_callback_that_finds_too_few_frames_plays_what_there_is_then_silence_and_counts_the_rest() {
    let (ring, mut consumer) = opened();
    let before = ring.starved_frames();
    let (left, right) = block(1.0, 100);
    ring.push(1, RATE, &left, &right).unwrap();
    let mut out = [(9.0, 9.0); 192];
    assert_eq!(ring.pop_into(&mut consumer, &mut out), PoppedFrames { first: 0, popped: 100, starved: 92 });
    assert_eq!(out[99], (100.0, -100.0));
    assert!(out[100..].iter().all(|frame| *frame == (0.0, 0.0)));
    assert_eq!(ring.starved_frames() - before, 92);
}

#[test]
fn the_ring_wraps_and_refuses_what_does_not_fit_without_waiting() {
    let (ring, mut consumer) = opened();
    let mut out = vec![(0.0, 0.0); 1000];
    let mut written = 0.0;
    for _ in 0..50 {
        let (left, right) = block(written, 1000);
        ring.push(1, RATE, &left, &right).unwrap();
        ring.pop_into(&mut consumer, &mut out);
        assert_eq!(out[999], (written + 999.0, -(written + 999.0)));
        written += 1000.0;
    }
    let (left, right) = block(0.0, HOSTED_RING_FRAMES);
    assert!(ring.push(1, RATE, &left, &right).is_ok(), "a full ring's worth fits an empty ring");
    assert_eq!(ring.push(1, RATE, &left[..1], &right[..1]), Err(PushRefusal::Full), "a frame more does not");
}

#[test]
fn a_push_names_its_opening_and_its_rate_and_is_refused_for_another_of_either() {
    let (ring, _) = opened();
    let (left, right) = block(0.0, 128);
    assert_eq!(ring.push(2, RATE, &left, &right), Err(PushRefusal::Gone), "an opening that is not current");
    assert_eq!(ring.push(1, 44_100, &left, &right), Err(PushRefusal::Rate), "frames rendered at 44.1 kHz for a stream at 48 kHz");
    ring.stream_started(44_100);
    assert_eq!(ring.push(1, RATE, &left, &right), Err(PushRefusal::Rate), "the stream restarted at another rate");
    assert_eq!(ring.push(1, 44_100, &left, &right), Ok(0));
    ring.close();
    assert_eq!(ring.push(1, 44_100, &left, &right), Err(PushRefusal::Gone), "a closed opening");
}

#[test]
fn a_second_pusher_is_told_busy_at_once_and_the_claim_is_given_back() {
    let (ring, _) = opened();
    let (left, right) = block(0.0, 128);
    ring.hold_claim();
    assert_eq!(ring.push(1, RATE, &left, &right), Err(PushRefusal::Busy));
    ring.claim.store(false, Ordering::Release);
    assert_eq!(ring.push(1, RATE, &left, &right), Ok(0));
    assert_eq!(ring.push(1, RATE, &left, &right), Ok(128), "each push gives the claim back");
}

#[test]
fn the_next_openings_first_block_is_queued_at_once_and_played_whole() {
    let (ring, mut consumer) = opened();
    let (left, right) = block(5.0, 256);
    ring.push(1, RATE, &left, &right).unwrap();
    ring.open(2);
    let (left, right) = block(1000.0, 128);
    assert_eq!(ring.push(2, RATE, &left, &right), Ok(256), "never refused while the stream has not yet flushed");
    assert_eq!(ring.queued(), 128, "the earlier opening's frames are not counted");
    let mut out = [(0.0, 0.0); 128];
    let popped = ring.pop_into(&mut consumer, &mut out);
    assert_eq!(popped.first, 256);
    assert_eq!(popped.popped, 128);
    assert!(out.iter().enumerate().all(|(i, frame)| frame.0 == 1000.0 + i as f32));
}

#[test]
fn a_block_an_earlier_opening_pushes_while_the_stream_reads_is_never_played_after_the_next_opening() {
    // The stream's callback has read the tail; then the earlier opening's thread
    // pushes a block and the next opening flushes; then the callback goes on.
    let (ring, mut consumer) = opened();
    let ring = Arc::new(ring);
    let stale = vec![0.5f32; 128];
    let inner = Arc::clone(&ring);
    BETWEEN_LOADS.with(|cell| {
        *cell.borrow_mut() = Some(Box::new(move || {
            inner.push(1, RATE, &stale, &stale).expect("the earlier opening's block fits");
            inner.open(2);
        }))
    });
    let mut out = [(9.0, 9.0); 192];
    ring.pop_into(&mut consumer, &mut out);
    for _ in 0..4 {
        ring.pop_into(&mut consumer, &mut out);
        assert!(out.iter().all(|frame| frame.0 != 0.5), "a frame of the earlier opening was played after the next one opened");
    }
}

#[test]
fn with_real_threads_no_frame_of_an_opening_is_played_once_the_stream_has_acted_on_the_next_and_none_is_lost_or_reordered_within_one() {
    // Each frame carries its opening in the left sample and its count in the right. A late thread of each
    // opening keeps pushing after the next opens; the stream pops all along and notes, for each pop, which
    // flush it had acted on by then. A frame of opening s in a pop made after the stream acted on the flush
    // of opening s + 1 is the fault; so is a gap or a step back in one opening's counts.
    let mut openings_heard = 0;
    for _ in 0..20 {
        let ring = Arc::new(HostedAudioRing::new());
        ring.stream_started(RATE);
        let opened = Arc::new(std::sync::Mutex::new(Vec::new()));
        let open = |serial: u64| {
            ring.open(serial);
            opened.lock().unwrap().push((serial, ring.flush.load(Ordering::Acquire) >> EPOCH_SHIFT));
        };
        open(1);
        let done = Arc::new(AtomicBool::new(false));
        let mut pushers = Vec::new();
        for serial in 1..=4u64 {
            let ring = Arc::clone(&ring);
            let done = Arc::clone(&done);
            pushers.push(std::thread::spawn(move || {
                let mut count = 0.0f32;
                while !done.load(Ordering::Relaxed) {
                    let left = [serial as f32; 64];
                    let right: Vec<f32> = (0..64).map(|i| count + i as f32).collect();
                    if ring.push(serial, RATE, &left, &right).is_ok() {
                        count += 64.0;
                    }
                    std::thread::yield_now();
                }
            }));
        }
        let consumer_ring = Arc::clone(&ring);
        let consumer_done = Arc::clone(&done);
        let frames_played = Arc::new(AtomicU64::new(0));
        let consumer_played = Arc::clone(&frames_played);
        let consumer = std::thread::spawn(move || {
            let mut consumer = HostedConsumer::new();
            let mut pops = Vec::new();
            let mut out = [(0.0f32, 0.0f32); 96];
            while !consumer_done.load(Ordering::Relaxed) {
                let popped = consumer_ring.pop_into(&mut consumer, &mut out);
                pops.push((consumer.epoch, out[..popped.popped].to_vec()));
                consumer_played.fetch_add(popped.popped as u64, Ordering::Relaxed);
                std::thread::yield_now();
            }
            pops
        });
        // Each opening is left open until the stream has played some of its frames, however long the
        // machine takes to run these threads (the other tests of this crate run beside them), and then
        // 3 ms more. A stream that plays nothing in 10 s is a failure.
        let let_it_play = || {
            let from = frames_played.load(Ordering::Relaxed);
            let began = std::time::Instant::now();
            while frames_played.load(Ordering::Relaxed) == from {
                assert!(began.elapsed() < std::time::Duration::from_secs(10), "the stream played no frame of the opening");
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        };
        for serial in 2..=4 {
            let_it_play();
            open(serial);
        }
        let_it_play();
        done.store(true, Ordering::Relaxed);
        for pusher in pushers {
            pusher.join().unwrap();
        }
        let pops = consumer.join().unwrap();
        let opened = opened.lock().unwrap().clone();
        let epoch_of = |serial: u64| opened.iter().find(|(s, _)| *s == serial).map(|(_, epoch)| *epoch);
        let mut last_count: std::collections::HashMap<u64, f32> = std::collections::HashMap::new();
        let mut played = 0;
        for (acted_on, frames) in &pops {
            for frame in frames {
                let serial = frame.0 as u64;
                if let Some(next) = epoch_of(serial + 1) {
                    assert!(*acted_on < next, "a frame of opening {serial} played after the stream acted on opening {}", serial + 1);
                }
                if let Some(count) = last_count.get(&serial) {
                    assert_eq!(frame.1, count + 1.0, "a frame of opening {serial} lost or out of order");
                }
                last_count.insert(serial, frame.1);
                played += 1;
            }
        }
        assert!(played > 0);
        openings_heard = openings_heard.max(last_count.len());
    }
    assert!(openings_heard >= 2, "in some run the stream played more than one opening");
}

#[test]
fn a_sound_that_stops_is_faded_out_and_never_cut() {
    let (ring, mut consumer) = opened();
    ring.push(1, RATE, &[0.8; 1024], &[0.8; 1024]).unwrap();
    play(&ring, &mut consumer, 192, 1);
    ring.close();
    // Nothing else sounds here; only the fade is heard.
    let heard = play(&ring, &mut consumer, 192, 4);
    let step = largest_step(0.8, &heard);
    assert!(step < 0.01, "the largest step from one frame to the next is {step}, a click");
    assert!(heard[FADE_FRAMES..].iter().all(|x| *x == 0.0), "silent after {FADE_FRAMES} frames");
    assert_eq!(ring.queued(), 0);
}

#[test]
fn a_sound_that_stops_with_nothing_queued_fades_from_its_last_frame() {
    let (ring, mut consumer) = opened();
    ring.push(1, RATE, &[0.4; 192], &[0.4; 192]).unwrap();
    play(&ring, &mut consumer, 192, 1);
    ring.open(2);
    let out = play(&ring, &mut consumer, 64, 1);
    assert!((out[0] - 0.4).abs() < 0.01, "the fade starts at the last frame played, {}", out[0]);
    assert!(out.windows(2).all(|pair| pair[1] <= pair[0]));
}

#[test]
fn a_restarted_stream_drops_what_was_queued_without_a_fade() {
    let (ring, mut consumer) = opened();
    ring.push(1, RATE, &[0.8; 512], &[0.8; 512]).unwrap();
    ring.stream_started(RATE);
    let mut fresh = HostedConsumer::new();
    let mut out = [(9.0, 9.0); 192];
    let popped = ring.pop_into(&mut fresh, &mut out);
    fresh.mix_fade(&mut out);
    assert_eq!(popped.popped, 0, "nothing queued before the restart is played");
    assert!(out.iter().all(|frame| *frame == (0.0, 0.0)));
    assert_eq!(ring.push(1, RATE, &[0.1; 128], &[0.1; 128]), Ok(512), "the opening goes on after the restart");
    let _ = &mut consumer;
}

#[test]
fn a_stalled_streams_queue_is_flushed_once_and_the_next_frames_play_clean() {
    let (ring, mut consumer) = opened();
    ring.push(1, RATE, &[0.8; 384], &[0.8; 384]).unwrap();
    ring.flush_for_stall(1);
    ring.flush_for_stall(1);
    assert_eq!(ring.queued(), 0);
    ring.push(1, RATE, &[0.2; 128], &[0.2; 128]).unwrap();
    let mut out = [(9.0, 9.0); 128];
    let popped = ring.pop_into(&mut consumer, &mut out);
    consumer.mix_fade(&mut out);
    assert_eq!(popped.popped, 128);
    assert!(out.iter().all(|frame| *frame == (0.2, 0.2)), "no stale frame and no fade");
    ring.flush_for_stall(2);
    assert_eq!(ring.queued(), 0, "another opening's stall does not flush this one");
}

fn view(queued: u64, callback: u64) -> ProducerView {
    ProducerView { current: true, rate_matches: true, queued, room: HOSTED_RING_FRAMES as u64 - queued, callback, since_callback_ns: 4_000_000 }
}

#[test]
fn the_thread_renders_until_a_callback_and_the_reserve_are_queued_and_rebuilds_a_shortfall_at_once() {
    assert_eq!(demand(view(0, 192), false, 128, 128), Demand::Render { note: false }, "after a shortfall");
    assert_eq!(demand(view(128, 192), false, 128, 128), Demand::Render { note: false }, "still short of the reserve");
    assert_eq!(demand(view(319, 192), false, 128, 128), Demand::Render { note: false });
    assert_eq!(demand(view(320, 192), false, 128, 128), Demand::Wait, "a callback and the reserve are queued");
}

#[test]
fn a_run_of_notes_brings_at_most_one_block_forward() {
    assert_eq!(demand(view(320, 192), true, 128, 128), Demand::Render { note: true });
    assert_eq!(demand(view(447, 192), true, 128, 128), Demand::Render { note: true });
    assert_eq!(demand(view(448, 192), true, 128, 128), Demand::Wait, "a second note does not add a second block");
}

#[test]
fn a_stopped_stream_another_opening_another_rate_or_no_room_render_nothing() {
    let stalled = ProducerView { since_callback_ns: STREAM_STALL_NS + 1, ..view(0, 192) };
    assert_eq!(demand(stalled, true, 128, 128), Demand::Stalled);
    let never = ProducerView { since_callback_ns: u64::MAX, ..view(0, 192) };
    assert_eq!(demand(never, false, 128, 128), Demand::Stalled, "a stream that has not called back yet");
    assert_eq!(demand(ProducerView { current: false, ..view(0, 192) }, false, 128, 128), Demand::Gone);
    assert_eq!(demand(ProducerView { rate_matches: false, ..view(0, 192) }, false, 128, 128), Demand::RateChanged);
    assert_eq!(demand(ProducerView { room: 127, ..view(0, 192) }, false, 128, 128), Demand::Wait);
}

#[test]
fn the_view_counts_time_since_the_last_callback_and_its_size() {
    let (ring, mut consumer) = opened();
    assert_eq!(ring.view(1, RATE, 10).since_callback_ns, u64::MAX, "no callback has ended since the stream started");
    ring.pop_into(&mut consumer, &mut [(0.0, 0.0); 192]);
    ring.callback_ended(192, 1_000);
    let seen = ring.view(1, RATE, 61_000_000);
    assert_eq!((seen.callback, seen.since_callback_ns), (192, 60_999_000));
    assert_eq!(demand(seen, false, 128, 128), Demand::Stalled);
}

#[test]
fn a_waiting_thread_wakes_when_a_callback_ends() {
    let ring = Arc::new(HostedAudioRing::new());
    let seen = ring.callbacks();
    let waker = Arc::clone(&ring);
    let callback = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        waker.callback_ended(192, 1);
    });
    let began = std::time::Instant::now();
    ring.wait_for_callback(seen, 5_000_000_000);
    assert!(began.elapsed() < std::time::Duration::from_secs(2), "woken by the callback, not by the five-second timeout");
    assert_ne!(ring.callbacks(), seen);
    callback.join().unwrap();
}

/// What the stream plays of the hosted synthesizer in callbacks of `frames`, `callbacks` times, as `render_frames` does.
fn play(ring: &HostedAudioRing, consumer: &mut HostedConsumer, frames: usize, callbacks: usize) -> Vec<f32> {
    let mut heard = Vec::new();
    for _ in 0..callbacks {
        let mut out = vec![(0.0f32, 0.0f32); frames];
        let popped = ring.pop_into(consumer, &mut out);
        consumer.shape(&mut out, popped.popped);
        consumer.mix_fade(&mut out);
        heard.extend(out.iter().map(|frame| frame.0));
    }
    heard
}

/// A 440 Hz sine of amplitude 0.5 at 48 kHz, from frame `from`.
fn sine(from: usize, frames: usize) -> Vec<f32> {
    (from..from + frames).map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin()).collect()
}

/// The largest step from one frame to the next, the first against `before`.
fn largest_step(before: f32, heard: &[f32]) -> f32 {
    std::iter::once(before).chain(heard.iter().copied()).zip(heard.iter()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

/// The largest change of slope from one frame to the next: a corner in the wave.
fn largest_corner(heard: &[f32]) -> f32 {
    heard.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max)
}

/// The sine's own largest step and change of slope: 0.5 x 2 pi 440 / 48000 and its square times 0.5.
const SINE_STEP: f32 = 0.5 * std::f32::consts::TAU * 440.0 / 48_000.0;
const SINE_CORNER: f32 = 0.5 * (std::f32::consts::TAU * 440.0 / 48_000.0) * (std::f32::consts::TAU * 440.0 / 48_000.0);

#[test]
fn a_shortfall_is_a_dip_never_a_click() {
    let (ring, mut consumer) = opened();
    let wave = sine(0, 300);
    ring.push(1, RATE, &wave, &wave).unwrap();
    let heard = play(&ring, &mut consumer, 192, 3);
    assert!(largest_step(0.0, &heard[1..]) <= 2.0 * SINE_STEP, "the largest step is {}: the stream ran dry mid-wave", largest_step(0.0, &heard[1..]));
    let more = sine(300, 600);
    ring.push(1, RATE, &more, &more).unwrap();
    let back = play(&ring, &mut consumer, 192, 3);
    assert!(largest_step(*heard.last().unwrap(), &back) <= 2.0 * SINE_STEP, "frames that come back fade in");
}

#[test]
fn closing_in_the_order_of_teardown_never_clicks() {
    // The hosted thread releases the notes, ends the sound, renders release rounds it does not push,
    // and closes: the stream holds 320 frames when the sound ends, then nothing more comes.
    let (ring, mut consumer) = opened();
    let wave = sine(0, 512);
    ring.push(1, RATE, &wave, &wave).unwrap();
    let first = play(&ring, &mut consumer, 192, 1);
    ring.end_sound(1);
    assert_eq!(ring.push(1, RATE, &wave[..128], &wave[..128]), Err(PushRefusal::Gone), "a release round is never queued");
    let mut heard = play(&ring, &mut consumer, 192, 2);
    let epoch = ring.flush.load(Ordering::Acquire);
    ring.close();
    assert_eq!(ring.flush.load(Ordering::Acquire), epoch, "the close after the sound ended flushes nothing more");
    heard.extend(play(&ring, &mut consumer, 192, 2));
    assert!(largest_step(*first.last().unwrap(), &heard) <= 2.0 * SINE_STEP, "a click of {}", largest_step(*first.last().unwrap(), &heard));
    assert!(heard[FADE_FRAMES..].iter().all(|x| *x == 0.0));
}

#[test]
fn a_close_after_the_ring_ran_dry_starts_no_second_edge() {
    // The order before the sound was ended first: the release rounds outlast what the stream holds.
    let (ring, mut consumer) = opened();
    let wave = sine(0, 320);
    ring.push(1, RATE, &wave, &wave).unwrap();
    let mut heard = play(&ring, &mut consumer, 192, 3);
    ring.close();
    heard.extend(play(&ring, &mut consumer, 192, 3));
    assert!(largest_step(0.0, &heard[1..]) <= 2.0 * SINE_STEP, "a click of {}", largest_step(0.0, &heard[1..]));
    assert!(heard[3 * 192..].iter().all(|x| x.abs() < 1.0e-6), "nothing after the dip has died away");
}

#[test]
fn a_second_fade_within_the_first_goes_on_from_the_level_the_first_has_reached() {
    let (ring, mut consumer) = opened();
    let wave = sine(0, 256);
    ring.push(1, RATE, &wave, &wave).unwrap();
    let first = play(&ring, &mut consumer, 192, 1);
    ring.close();
    let fading = play(&ring, &mut consumer, 64, 1);
    ring.open(2);
    ring.close();
    let rest = play(&ring, &mut consumer, 64, 6);
    let heard: Vec<f32> = first.iter().chain(&fading).chain(&rest).copied().collect();
    assert!(largest_step(0.0, &heard[1..]) <= 2.0 * SINE_STEP, "the largest step is {}: the first fade jumped", largest_step(0.0, &heard[1..]));
}

#[test]
fn a_fade_over_fewer_frames_than_its_length_has_no_corner() {
    let (ring, mut consumer) = opened();
    let wave = sine(0, 292);
    ring.push(1, RATE, &wave, &wave).unwrap();
    let first = play(&ring, &mut consumer, 192, 1);
    ring.close();
    let heard: Vec<f32> = first.iter().copied().chain(play(&ring, &mut consumer, 192, 3)).collect();
    // A fade of a cosine gain over 256 frames adds at most about 2 x amplitude x (pi / 256)^2 of slope change.
    let allowed = 3.0 * SINE_CORNER + 2.0 * 0.5 * (std::f32::consts::PI / FADE_FRAMES as f32).powi(2) + 1.0e-4;
    eprintln!("largest corner {} (the sine's own {SINE_CORNER}), allowed {allowed}", largest_corner(&heard));
    assert!(largest_corner(&heard) <= allowed, "a corner of {} against {allowed}", largest_corner(&heard));
}
