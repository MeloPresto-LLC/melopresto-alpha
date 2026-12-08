// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The lesson click: the one sound MeloPresto Jammer's engine makes itself.
//!
//! A lesson's metronome click is not a note. It is a short burst the output
//! stream's callback computes and adds to whatever the stream plays: a sine
//! of one fixed frequency under an envelope that dies away, 30 ms long. It
//! is the app's own sound, as the vibration of the Blue Axis cue is the
//! app's own: it is never sent to a synthesizer or to a MIDI destination and
//! never recorded as a note, and it sounds whether or not a synthesizer can
//! sound. It uses nothing of the MeloPresto Sound library and nothing of the
//! Kernel's sound production.
//!
//! Threads. The app's thread asks for a click with one atomic store
//! ([`LessonClickRequest::ask`]). The callback takes the request with one
//! atomic swap and computes each frame from the frame's number: no table, no
//! allocation, no lock, no wait (`RT-001`). A click asked for while one
//! sounds starts again from its first frame.
//!
//! A click sounds when it is asked for or not at all. A request carries the
//! monotonic time it was asked at; the callback drops one that has waited
//! more than 100 ms, and stopping the stream clears a waiting one. So a
//! click asked for while the stream is stopped does not sound when the
//! stream next starts.
//!
//! The click is added to whatever the stream plays. While it sounds, and
//! only then, the sum passes through a fixed soft knee ([`click_onto`]): a
//! sum within ±0.9 of full scale is
//! unchanged bit for bit, and one past it bends so that it never passes full
//! scale. A click over a quiet or
//! silent stream is therefore exactly the click, and a click over a
//! synthesizer at full scale does not clip. With no click sounding the
//! stream's frames are not touched.
//!
//! The knee makes no step. It is measured from the stream's own sample
//! ([`click_onto`]): a stream sample already past 0.9 is left exactly as it
//! is, and only the click's push further from zero is bent into the room
//! left below full scale. So where a click starts or ends the output is the
//! stream's own sample, however loud; and while the stream is within full
//! scale, so is the stream with the click, at every frame. A stream sample
//! that is itself past full scale stays as it is, as with no click; the
//! platform clips it as before.
//!
//! Every number here is the app's own choice, kept in this one file.

use std::sync::atomic::{AtomicU64, Ordering};

/// How long a click lasts.
pub(crate) const CLICK_SECONDS: f32 = 0.030;
/// The time in which the click's envelope falls to 1/e of its start.
const CLICK_DECAY_SECONDS: f32 = 0.006;
/// The frequency of an ordinary click, and of the accented click of a bar's first beat.
pub(crate) const CLICK_HZ: f32 = 1_000.0;
pub(crate) const ACCENT_HZ: f32 = 1_500.0;
/// The level the click's envelope starts at, of full scale (1.0): an
/// ordinary click's and an accented one's. The click's highest sample is a
/// little below it, because the sine's first crest comes a quarter period in.
pub(crate) const CLICK_LEVEL: f32 = 0.35;
pub(crate) const ACCENT_LEVEL: f32 = 0.5;

/// No request waits. A request is its kind in the two low bits and, above
/// them, the monotonic time it was asked at, in microseconds.
const NONE: u64 = 0;
const CLICK: u64 = 1;
const ACCENT: u64 = 2;
const KIND_BITS: u32 = 2;

/// A request older than this when the callback takes it is dropped: a click
/// asked for while the stream was stopped, or while its callback did not
/// run, must not sound late.
pub(crate) const REQUEST_LIVES_MICROS: u64 = 100_000;

/// The level, of full scale, up to which the summed output is left as it is
/// while a click sounds; see [`soft_knee`].
pub(crate) const KNEE: f32 = 0.9;

/// The knee over silence, kept for the tests as the plain statement of the
/// bend that [`click_onto`] makes when the stream's own sample is within the
/// knee: a sample within ±[`KNEE`] is returned as it is, bit for bit; past
/// the knee it bends towards full scale and never passes it,
/// `KNEE + (1 - KNEE) * over / (1 + over)`, where `over` is how far the
/// sample is past the knee, in units of the room left above it. The stream's
/// callback uses [`click_onto`] alone.
#[cfg(test)]
pub(crate) fn soft_knee(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= KNEE {
        return sample;
    }
    if size.is_nan() {
        return 0.0;
    }
    let room = 1.0 - KNEE;
    let over = (size - KNEE) / room;
    let bent = if over.is_finite() { KNEE + room * (over / (1.0 + over)) } else { 1.0 };
    bent.min(1.0).copysign(sample)
}

/// The click's sample `click` added to the stream's sample `hosted`, kept
/// within full scale without a step anywhere.
///
/// The sum is the plain sum, bit for bit, in two cases: while it is within
/// ±[`KNEE`]; and while it lies on the same side of zero as the stream's own
/// sample and is no further from zero than that sample (the click moving the
/// sample towards zero without crossing zero past the knee, or not at all).
/// Otherwise it bends, from the level it starts to bend at (`from`: the
/// stream's own sample where that is past the knee on the sum's side of
/// zero, and the knee in every other case, which includes a click that
/// carries the sum across zero and past the knee on the far side) into the
/// room left below full scale:
/// `from + (1 − from) × over / (1 + over)`, `over = (|sum| − from) / (1 − from)`.
///
/// What follows from that. With no click (`click` zero) the result is the
/// stream's sample itself, so the waveform has no step where a click starts
/// or ends, however loud the stream is. The result moves no more than the
/// stream's sample and the click's sample move, so the knee adds no step of
/// its own in between. While the stream's own sample is within full scale,
/// the result is within full scale, at every frame of the click. A stream
/// sample that is itself past full scale is left as it is (the click cannot
/// push it further out; the platform clips it as it does with no click).
/// It is arithmetic alone and keeps nothing from one sample to the next.
/// A sum that is not a number becomes silence.
pub(crate) fn click_onto(hosted: f32, click: f32) -> f32 {
    let sum = hosted + click;
    let size = sum.abs();
    if size <= KNEE {
        return sum;
    }
    if size.is_nan() {
        return 0.0;
    }
    // Where the stream's own sample stands on the sum's side of zero.
    let own = if (hosted < 0.0) == (sum < 0.0) { hosted.abs() } else { 0.0 };
    let from = if own > KNEE { own } else { KNEE };
    if size <= from {
        return sum;
    }
    if from >= 1.0 {
        return from.copysign(sum);
    }
    let room = 1.0 - from;
    let over = (size - from) / room;
    let bent = if over.is_finite() { from + room * (over / (1.0 + over)) } else { 1.0 };
    bent.min(1.0).copysign(sum)
}

/// The monotonic time a request is stamped with and its age is measured on:
/// the clock the callback already reads.
#[cfg(not(test))]
fn now_ns() -> u64 {
    crate::hosted_audio::now_ns()
}

/// Under tests, a clock that stands still unless a test moves it.
#[cfg(test)]
fn now_ns() -> u64 {
    test_clock::CLOCK_NS.with(|clock| clock.get())
}

/// The app's request for a click, waiting for the callback. The latest request wins.
pub(crate) struct LessonClickRequest(AtomicU64);

impl LessonClickRequest {
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(NONE))
    }

    /// The app's thread: the next callback starts a click, if it comes within
    /// [`REQUEST_LIVES_MICROS`] of this moment.
    pub(crate) fn ask(&self, accent: bool) {
        let asked_micros = now_ns() / 1_000;
        self.0.store((asked_micros << KIND_BITS) | if accent { ACCENT } else { CLICK }, Ordering::Release);
    }

    /// The callback: the click asked for since the last call, and whether it
    /// is accented. A request that has waited too long is taken and dropped.
    /// The clock is read only when a request waits.
    pub(crate) fn take(&self) -> Option<bool> {
        let request = self.0.swap(NONE, Ordering::AcqRel);
        if request == NONE {
            return None;
        }
        let waited_micros = (now_ns() / 1_000).saturating_sub(request >> KIND_BITS);
        if waited_micros > REQUEST_LIVES_MICROS {
            return None;
        }
        Some(request & ((1 << KIND_BITS) - 1) == ACCENT)
    }

    /// The output stream has been stopped: no click waits for its next start.
    pub(crate) fn clear(&self) {
        self.0.store(NONE, Ordering::Release);
    }
}

/// The frames a click lasts at `sample_rate`.
pub(crate) fn click_frames(sample_rate: f32) -> u32 {
    (CLICK_SECONDS * sample_rate) as u32
}

/// Frame `frame` of a click at `sample_rate`, in both channels: the sine
/// under an envelope that decays and reaches zero at the click's last
/// frame, so neither end of the click is a step. Zero past the end.
pub(crate) fn click_sample(sample_rate: f32, accent: bool, frame: u32) -> f32 {
    let frames = click_frames(sample_rate);
    if frame >= frames {
        return 0.0;
    }
    let (hz, level) = if accent { (ACCENT_HZ, ACCENT_LEVEL) } else { (CLICK_HZ, CLICK_LEVEL) };
    let seconds = frame as f32 / sample_rate;
    let envelope = (-seconds / CLICK_DECAY_SECONDS).exp() * (1.0 - frame as f32 / frames as f32);
    level * envelope * (std::f32::consts::TAU * hz * seconds).sin()
}

/// The click that sounds, if one does. Owned by the output stream's callback.
pub(crate) struct LessonClick {
    sample_rate: f32,
    accent: bool,
    /// The next frame to play; at or past the click's length, nothing sounds.
    frame: u32,
}

impl LessonClick {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self { sample_rate, accent: false, frame: u32::MAX }
    }

    pub(crate) fn stop(&mut self) {
        self.frame = u32::MAX;
    }

    /// Adds the click to `out`: first starts the one `request` holds, if any.
    /// While the click sounds, each sample of it is added by [`click_onto`],
    /// which keeps the sum within full scale without a step; a frame the
    /// click does not reach is not touched.
    /// Callback: no allocation, no lock, no wait.
    pub(crate) fn mix(&mut self, request: &LessonClickRequest, out: &mut [(f32, f32)]) {
        if let Some(accent) = request.take() {
            self.accent = accent;
            self.frame = 0;
        }
        let frames = click_frames(self.sample_rate);
        for frame in out.iter_mut() {
            if self.frame >= frames {
                return;
            }
            let sample = click_sample(self.sample_rate, self.accent, self.frame);
            frame.0 = click_onto(frame.0, sample);
            frame.1 = click_onto(frame.1, sample);
            self.frame += 1;
        }
    }
}

/// The tests' monotonic clock, one for each test's thread: it stands still
/// unless the test moves it, so no test depends on how fast it runs.
#[cfg(test)]
pub(crate) mod test_clock {
    thread_local! {
        pub(crate) static CLOCK_NS: std::cell::Cell<u64> = const { std::cell::Cell::new(1_000_000_000) };
    }

    /// Moves this thread's clock on by `ms` milliseconds.
    pub(crate) fn pass_ms(ms: u64) {
        CLOCK_NS.with(|clock| clock.set(clock.get() + ms * 1_000_000));
    }
}

#[cfg(test)]
mod tests {
    use super::test_clock::pass_ms;
    use super::*;

    fn played(click: &mut LessonClick, request: &LessonClickRequest, callbacks: usize, callback_frames: usize) -> Vec<f32> {
        let mut heard = Vec::new();
        for _ in 0..callbacks {
            let mut out = vec![(0.0f32, 0.0f32); callback_frames];
            click.mix(request, &mut out);
            assert!(out.iter().all(|frame| frame.0 == frame.1), "the click is the same in both channels");
            heard.extend(out.iter().map(|frame| frame.0));
        }
        heard
    }

    #[test]
    fn nothing_sounds_until_a_click_is_asked_for() {
        let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
        assert!(played(&mut click, &request, 4, 192).iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn a_click_is_30_ms_at_its_stated_level_and_pitch_and_then_silent() {
        for (rate, accent, hz, level) in [(48_000.0f32, false, CLICK_HZ, CLICK_LEVEL), (48_000.0, true, ACCENT_HZ, ACCENT_LEVEL), (44_100.0, false, CLICK_HZ, CLICK_LEVEL)] {
            let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(rate));
            request.ask(accent);
            let heard = played(&mut click, &request, 12, 192);
            let frames = click_frames(rate) as usize;
            assert_eq!(frames, (0.030 * rate) as usize, "30 ms");
            assert!(heard[frames..].iter().all(|sample| *sample == 0.0), "silent after 30 ms");
            let peak = heard.iter().fold(0.0f32, |most, sample| most.max(sample.abs()));
            assert!(peak <= level && peak >= 0.9 * level, "the highest sample {peak} is just below the stated level {level}");
            assert_eq!(heard[0], 0.0, "it starts at zero: no step");
            assert!(heard[frames - 1].abs() < 0.001 * level, "and ends at zero");
            // Its pitch: the sine crosses zero going up once a period.
            let rises = heard[..frames].windows(2).filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0).count();
            let periods = (hz * CLICK_SECONDS) as usize;
            assert!(rises.abs_diff(periods) <= 1, "{rises} periods of {hz} Hz in 30 ms, not {periods}");
        }
    }

    #[test]
    fn a_click_is_the_same_in_any_callback_size_and_an_accent_differs_from_a_click() {
        let whole = |accent: bool, callback: usize| {
            let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
            request.ask(accent);
            let mut heard = played(&mut click, &request, 3_000 / callback + 1, callback);
            heard.truncate(1_500);
            heard
        };
        assert_eq!(whole(false, 96), whole(false, 512));
        assert_eq!(whole(true, 192), whole(true, 37));
        assert_ne!(whole(false, 192), whole(true, 192));
    }

    #[test]
    fn a_click_asked_for_while_one_sounds_starts_again_and_the_latest_request_wins() {
        let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
        request.ask(false);
        let first = played(&mut click, &request, 1, 192);
        request.ask(false);
        request.ask(true);
        let second = played(&mut click, &request, 1, 192);
        assert_ne!(first, second);
        assert_eq!(second[10], click_sample(48_000.0, true, 10), "the accent, from its first frame");
        assert!(request.take().is_none(), "a request is taken once");
    }

    fn mixed_into(hosted: &[(f32, f32)], accent: Option<bool>) -> Vec<(f32, f32)> {
        let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
        if let Some(accent) = accent {
            request.ask(accent);
        }
        let mut out = hosted.to_vec();
        for callback in out.chunks_mut(192) {
            click.mix(&request, callback);
        }
        out
    }

    /// The cases of a loud synthesizer: at full scale in each direction and in both, a square wave between the two, and past full scale.
    fn loud_cases(frames: usize) -> Vec<Vec<(f32, f32)>> {
        vec![
            vec![(1.0, 1.0); frames],
            vec![(-1.0, -1.0); frames],
            vec![(1.0, -1.0); frames],
            (0..frames).map(|frame| if frame / 24 % 2 == 0 { (1.0, 1.0) } else { (-1.0, -1.0) }).collect(),
            vec![(0.95, -0.95); frames],
            vec![(1.5, -1.5); frames],
            vec![(3.0, -3.0); frames],
        ]
    }

    #[test]
    fn full_scale_hosted_frames_plus_an_accent_stay_within_full_scale() {
        let sounding = click_frames(48_000.0) as usize;
        let frames = sounding + 400;
        for hosted in &loud_cases(frames) {
            for accent in [true, false] {
                let heard = mixed_into(hosted, Some(accent));
                let sums_past_full_scale = hosted[..sounding].iter().enumerate().filter(|(frame, hosted)| (hosted.0 + click_sample(48_000.0, accent, *frame as u32)).abs() > 1.0).count();
                assert!(sums_past_full_scale > 100 || hosted[0].0 < 1.0, "the case does take the plain sum past full scale ({sums_past_full_scale} frames)");
                for (frame, sample) in heard[..sounding].iter().enumerate() {
                    // Within full scale at every frame of the click, the first millisecond included; a
                    // synthesizer that is itself past full scale is never pushed further out.
                    let limit = (hosted[frame].0.abs().max(1.0), hosted[frame].1.abs().max(1.0));
                    assert!(sample.0.abs() <= limit.0 && sample.1.abs() <= limit.1, "frame {frame} of hosted {:?} with a click is {sample:?}", hosted[frame]);
                }
                // The click is heard wherever it moves the sample towards zero. (The square wave here has the ordinary
                // click's own frequency and phase and stands at full scale on the click's side at every frame: it
                // leaves the click no room at all, and the frames are then the synthesizer's own.)
                let steady = hosted[0] == hosted[30];
                assert!(!steady || heard[..sounding] != hosted[..sounding], "the click is in it: hosted {:?}, accent {accent}", hosted[0]);
                assert_eq!(heard[sounding..], hosted[sounding..], "after the click the frames are the synthesizer's own again");
            }
        }
    }

    /// The waveform has no step where the click starts or ends, however loud
    /// the synthesizer is: at the click's first frame the output is the
    /// synthesizer's own sample, bit for bit, and from any frame to the next
    /// the output moves by no more than the synthesizer's sample and the
    /// click's sample move.
    #[test]
    fn a_click_makes_no_step_at_its_edges_or_between_however_loud_the_synthesizer() {
        let sounding = click_frames(48_000.0) as usize;
        let before = 96;
        let steady = |level: f32| vec![(level, -level); before + sounding + 96];
        let square = |level: f32| (0..before + sounding + 96).map(|frame| if frame / 24 % 2 == 0 { (level, -level) } else { (-level, level) }).collect::<Vec<_>>();
        let mut cases = Vec::new();
        for level in [1.0f32, 1.5, 3.0, 0.95] {
            cases.push(steady(level));
            cases.push(steady(-level));
            cases.push(square(level));
        }
        for hosted in &cases {
            for accent in [true, false] {
                let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
                let mut heard = hosted.clone();
                click.mix(&request, &mut heard[..before]);
                request.ask(accent);
                for callback in heard[before..].chunks_mut(192) {
                    click.mix(&request, callback);
                }
                let clicks: Vec<f32> = (0..hosted.len()).map(|frame| if frame >= before { click_sample(48_000.0, accent, (frame - before) as u32) } else { 0.0 }).collect();
                // The first frame of the click is the synthesizer's own sample (the click starts at zero), and so is the frame after its last.
                assert_eq!((heard[before].0.to_bits(), heard[before].1.to_bits()), (hosted[before].0.to_bits(), hosted[before].1.to_bits()));
                assert_eq!(heard[before + sounding], hosted[before + sounding]);
                let mut largest_step_added = 0.0f32;
                for frame in 1..heard.len() {
                    let moved = (heard[frame].0 - heard[frame - 1].0).abs();
                    let inputs_moved = (hosted[frame].0 - hosted[frame - 1].0).abs() + (clicks[frame] - clicks[frame - 1]).abs();
                    largest_step_added = largest_step_added.max(moved - inputs_moved);
                    assert!(moved <= inputs_moved + 1.0e-6, "hosted {:?}, frame {}: the output moves {moved}, the synthesizer and the click together {inputs_moved}", hosted[0], frame as i64 - before as i64);
                }
                assert!(largest_step_added <= 1.0e-6);
            }
        }
    }

    #[test]
    fn the_click_is_bent_from_where_the_synthesizer_itself_stands() {
        // Within the knee, and whenever the click moves the sample towards zero: the plain sum, bit for bit.
        for (hosted, click) in [(0.0f32, 0.5f32), (0.4, 0.5), (-0.4, -0.5), (0.95, -0.3), (-1.0, 0.5), (1.5, -0.2), (3.0, -0.5), (0.95, 0.0), (1.5, 0.0), (-3.0, 0.0), (-0.0, 0.0)] {
            assert_eq!(click_onto(hosted, click).to_bits(), (hosted + click).to_bits(), "{hosted} with a click of {click}");
        }
        // Over silence it is the knee itself.
        for click in [0.95f32, -1.2, 2.0, 0.9, 0.5] {
            assert_eq!(click_onto(0.0, click).to_bits(), soft_knee(click).to_bits());
        }
        // A synthesizer between the knee and full scale: the click's push outwards goes into the room that is left.
        let bent = click_onto(0.95, 0.5);
        assert!(bent > 0.95 && bent < 1.0, "{bent}");
        assert_eq!(bent, 0.95 + (1.0 - 0.95) * ((0.5 / (1.0 - 0.95)) / (1.0 + 0.5 / (1.0 - 0.95))));
        assert_eq!(click_onto(-0.95, -0.5), -bent, "the same in both directions");
        // At or past full scale there is no room: the synthesizer's own sample, exactly.
        for hosted in [1.0f32, 1.5, 3.0, -1.0, -3.0, f32::MAX, f32::INFINITY] {
            let outward = 0.5f32.copysign(hosted);
            assert_eq!(click_onto(hosted, outward).to_bits(), hosted.to_bits(), "{hosted}");
        }
        // The click crossing zero from a loud sample meets the plain knee on the other side.
        assert_eq!(click_onto(0.3, -1.5), soft_knee(-1.2));
        // Also when the sum ends no further from zero than the sample was: across zero and past the knee it is bent, not the plain sum.
        assert_eq!(click_onto(0.95, -1.9), soft_knee(-0.95));
        assert_ne!(click_onto(0.95, -1.9), 0.95 - 1.9);
        assert_eq!(click_onto(0.95, -1.8).to_bits(), (0.95f32 - 1.8).to_bits(), "across zero and within the knee: the plain sum");
        // No step as the synthesizer's sample passes the knee or reaches full scale, and never past full scale from within it.
        let mut last = click_onto(0.0, 0.4);
        for step in 1..=20_000 {
            let hosted = step as f32 * 0.000_05;
            let out = click_onto(hosted, 0.4);
            assert!(out <= 1.0 && out >= hosted, "{hosted} gives {out}");
            assert!((out - last).abs() <= 0.000_05 + 1.0e-6, "a step of {} as the synthesizer's sample reaches {hosted}", out - last);
            last = out;
        }
        assert_eq!(click_onto(f32::NAN, 0.2), 0.0);
        assert_eq!(click_onto(0.2, f32::NAN), 0.0);
    }

    #[test]
    fn frames_under_the_knee_with_a_click_are_the_exact_sum() {
        let frames = click_frames(48_000.0) as usize;
        for level in [0.0f32, 0.25, -0.25, 0.39, -0.39] {
            let hosted = vec![(level, -level); frames + 96];
            let heard = mixed_into(&hosted, Some(true));
            for (frame, sample) in heard[..frames].iter().enumerate() {
                let click = click_sample(48_000.0, true, frame as u32);
                assert!((level + click).abs() <= KNEE && (-level + click).abs() <= KNEE, "the case stays under the knee");
                assert_eq!((sample.0.to_bits(), sample.1.to_bits()), ((level + click).to_bits(), (-level + click).to_bits()), "frame {frame} at level {level}");
            }
            assert!(heard[..frames].iter().any(|sample| sample.0 != level), "the click is in it");
        }
    }

    #[test]
    fn with_no_click_sounding_the_hosted_frames_pass_through_bit_for_bit() {
        // Whatever the synthesizer gives, also past full scale, a negative zero and a value that is not a number.
        let hosted: Vec<(f32, f32)> = (0..2_400)
            .map(|frame| match frame % 6 {
                0 => (1.0, -1.0),
                1 => (1.75, -3.5),
                2 => (-0.0, 0.0),
                3 => (f32::NAN, 0.95),
                4 => (0.900_000_1, -0.899_999_9),
                _ => ((frame as f32 * 0.37).sin(), (frame as f32 * 0.11).cos() * 2.0),
            })
            .collect();
        let bits = |frames: &[(f32, f32)]| frames.iter().map(|frame| (frame.0.to_bits(), frame.1.to_bits())).collect::<Vec<_>>();
        assert_eq!(bits(&mixed_into(&hosted, None)), bits(&hosted), "no click was asked for");
        // And once a click has ended, from its last frame on.
        let heard = mixed_into(&hosted, Some(false));
        let sounding = click_frames(48_000.0) as usize;
        assert_eq!(bits(&heard[sounding..]), bits(&hosted[sounding..]));
        assert_ne!(bits(&heard[..sounding]), bits(&hosted[..sounding]));
    }

    #[test]
    fn the_knee_leaves_a_sample_within_it_alone_and_bends_the_rest_towards_full_scale_without_passing_it() {
        for sample in [0.0f32, -0.0, 1.0e-30, 0.5, -0.5, 0.899_999_9, KNEE, -KNEE] {
            assert_eq!(soft_knee(sample).to_bits(), sample.to_bits(), "{sample} is within the knee");
        }
        // Past the knee: below the plain sample, above the knee, never past full scale, rising with the sample, and odd.
        let mut last = KNEE;
        for step in 1..=20_000 {
            let sample = KNEE + step as f32 * 0.000_5;
            let bent = soft_knee(sample);
            assert!(bent > KNEE && bent < sample && bent <= 1.0, "{sample} bends to {bent}");
            assert!(bent >= last, "the bend rises: {sample} gives {bent} after {last}");
            assert_eq!(soft_knee(-sample).to_bits(), (-bent).to_bits(), "the same in both directions");
            last = bent;
        }
        // No step at the knee: just past it the bend follows the sample.
        let just_past = KNEE + 1.0e-4;
        assert!((soft_knee(just_past) - just_past).abs() < 1.0e-6);
        // The largest samples there are, and what is no number.
        assert_eq!(soft_knee(f32::MAX), 1.0);
        assert_eq!(soft_knee(f32::INFINITY), 1.0);
        assert_eq!(soft_knee(f32::NEG_INFINITY), -1.0);
        assert_eq!(soft_knee(f32::NAN), 0.0);
        // The stated form, in a few places: knee + (1 - knee) * over / (1 + over), over = (sample - knee) / (1 - knee).
        assert_eq!(soft_knee(1.0), KNEE + (1.0 - KNEE) * 0.5);
        assert_eq!(soft_knee(-1.4), -(KNEE + (1.0 - KNEE) * (((1.4 - KNEE) / (1.0 - KNEE)) / (1.0 + (1.4 - KNEE) / (1.0 - KNEE)))));
    }

    #[test]
    fn a_click_asked_for_more_than_100_ms_ago_is_dropped_and_never_sounds() {
        for (age_ms, sounds) in [(0u64, true), (40, true), (100, true), (101, false), (150, false), (60_000, false)] {
            let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
            request.ask(true);
            // The stream was stopped, or its callback did not run, for this long.
            pass_ms(age_ms);
            let heard = played(&mut click, &request, 12, 192);
            assert_eq!(heard.iter().any(|sample| *sample != 0.0), sounds, "a click asked for {age_ms} ms before the callback");
            assert!(request.take().is_none(), "the request is gone either way");
            // A click asked for now sounds, whatever went before.
            request.ask(false);
            assert!(played(&mut click, &request, 1, 192).iter().any(|sample| *sample != 0.0));
        }
    }

    #[test]
    fn a_later_request_replaces_an_old_one_and_is_judged_by_its_own_time() {
        let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
        request.ask(false);
        pass_ms(500);
        request.ask(true);
        pass_ms(20);
        let heard = played(&mut click, &request, 1, 192);
        assert_eq!(heard[10], click_sample(48_000.0, true, 10), "the accent asked for 20 ms ago sounds");
    }

    #[test]
    fn stopping_the_stream_clears_a_waiting_click() {
        let (request, mut click) = (LessonClickRequest::new(), LessonClick::new(48_000.0));
        request.ask(true);
        request.clear();
        assert!(played(&mut click, &request, 4, 192).iter().all(|sample| *sample == 0.0), "the stream started again at once and no click sounds");
        assert!(request.take().is_none());
    }

    /// The knee is arithmetic alone: no call into a mathematics library,
    /// whose last bits differ between platforms.
    #[test]
    fn the_knee_calls_no_mathematics_library_and_holds_no_state() {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lesson_click.rs")).unwrap();
        for function in ["pub(crate) fn soft_knee(sample: f32) -> f32 {", "pub(crate) fn click_onto(hosted: f32, click: f32) -> f32 {"] {
            let start = text.find(function).unwrap_or_else(|| panic!("no `{function}`"));
            let body = &text[start..start + text[start..].find("\n}\n").unwrap()];
            for forbidden in ["tanh", ".exp(", ".sin(", ".cos(", ".powf(", ".powi(", ".sqrt(", ".ln(", ".atan(", "static", "self", "mut "] {
                assert!(!body.contains(forbidden), "`{function}` holds `{forbidden}`");
            }
        }
        let start = text.find("pub(crate) fn soft_knee(sample: f32) -> f32 {").unwrap();
        let body = &text[start..start + text[start..].find("\n}\n").unwrap()];
        assert!(body.contains("copysign") && body.contains("KNEE"));
    }

    /// The click's code asks for no memory and takes no lock: it holds
    /// nothing that could.
    #[test]
    fn the_click_holds_nothing_that_allocates_locks_or_waits() {
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lesson_click.rs")).unwrap();
        let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
        assert!(code.len() < text.len(), "the tests are left out of what is read");
        for forbidden in ["Vec<", "vec!", "Box<", "String", "Mutex", ".lock(", "sleep", "melo_api", "ModalEngine"] {
            assert!(!code.contains(forbidden), "the click's code holds `{forbidden}`");
        }
    }
}
