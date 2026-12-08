// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The ring that carries a hosted AAP (Audio Plugins For Android)
//! synthesizer's audio to MeloPresto Jammer's one output stream.
//!
//! The app's hosted-synthesizer thread renders the plug-in's blocks and
//! pushes each here; the output stream's callback pops what it plays. The
//! callback neither allocates, locks nor waits (RT-001): when too few frames
//! are queued it plays what there is and then silence, and counts the frames
//! it lacked.
//!
//! Who writes what. The callback alone moves `head`. A pusher moves `tail`,
//! and only while it holds `claim`, a flag taken with one compare-and-swap
//! and never waited for: a second pusher (a late thread of an earlier
//! opening) is told "busy" at once. Opening, closing and a stream's restart
//! take `claim` too, briefly, so that they see every push already finished:
//! each records a flush, the position up to which every queued frame belongs
//! to what came before, and the callback skips to that position. Because the
//! position is recorded under `claim`, a push of an earlier opening is either
//! inside it (and skipped) or refused; a push of the next opening is beyond it
//! (and played). A flush that ends a sound asks the callback to fade what it
//! skips over [`FADE_FRAMES`] frames instead of cutting it.
//!
//! Positions are counted in frames from the ring's start and never wrap, so
//! a push states where its block starts and a pop states where what it took
//! starts: a reader of both can say in which callback, and at which frame of
//! it, any frame the plug-in rendered was played.
//!
//! Pacing. The hosted thread asks [`HostedAudioRing::demand`] whether to
//! render: it renders while fewer frames are queued than one callback takes
//! plus a reserve, so a shortfall is rebuilt at once by rendering block after
//! block; a waiting note may bring one block forward, never more. The
//! callback wakes a waiting hosted thread through a futex (a kernel wait
//! queue on one word; the waker never blocks). When no callback has come for
//! [`STREAM_STALL_NS`], the stream has stopped: the thread renders nothing,
//! what is queued is flushed, and rendering starts clean when callbacks
//! come again.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

/// Frames the ring holds: 85 ms at 48 kHz, far more than the reserve the
/// hosted thread keeps ahead of the stream.
pub(crate) const HOSTED_RING_FRAMES: usize = 4096;

/// How long a hosted sound that stops is faded instead of cut: 5.3 ms at
/// 48 kHz, long enough that the end makes no click.
pub(crate) const FADE_FRAMES: usize = 256;

/// With no callback for this long the stream has stopped (route lost, audio
/// focus lost, stream disconnected): ten times the longest callback period
/// a Bluetooth route gives, and far less than the ring holds.
pub(crate) const STREAM_STALL_NS: u64 = 50_000_000;

const POSITION_BITS: u32 = 48;
const POSITION_MASK: u64 = (1 << POSITION_BITS) - 1;
const FADE_BIT: u64 = 1 << POSITION_BITS;
const EPOCH_SHIFT: u32 = POSITION_BITS + 1;

/// What one pop took: the position of its first frame, how many frames it
/// took, and how many it lacked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoppedFrames {
    pub first: u64,
    pub popped: usize,
    pub starved: usize,
}

/// Why a push was not queued. Each is told at once; none waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PushRefusal {
    /// The serial is not the current opening's: its synthesizer no longer plays.
    Gone,
    /// The frames were rendered at another rate than the stream's.
    Rate,
    /// Another pusher holds the claim for the moment.
    Busy,
    /// The block does not fit.
    Full,
}

/// What the hosted thread is told to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Demand {
    /// Render a block now; `note` when a note the stream took is waiting.
    Render { note: bool },
    /// Nothing to render yet.
    Wait,
    /// No callback has come for [`STREAM_STALL_NS`]: render nothing.
    Stalled,
    /// The opening is no longer current.
    Gone,
    /// The stream now runs at another rate than the plug-in's.
    RateChanged,
}

/// What the hosted thread sees of the ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProducerView {
    pub current: bool,
    pub rate_matches: bool,
    /// Frames queued for the stream, flushed ones not counted.
    pub queued: u64,
    /// Free cells, counting cells a flush has not yet given back.
    pub room: u64,
    /// The frames the stream's last callback took.
    pub callback: u64,
    /// Nanoseconds since the last callback ended; `u64::MAX` before the first.
    pub since_callback_ns: u64,
}

/// The pacing rule, apart from any clock or thread so that it can be tested
/// alone. `reserve` and `block` are in frames.
pub(crate) fn demand(view: ProducerView, note_waiting: bool, reserve: u64, block: u64) -> Demand {
    if !view.current {
        return Demand::Gone;
    }
    if !view.rate_matches {
        return Demand::RateChanged;
    }
    if view.since_callback_ns > STREAM_STALL_NS {
        return Demand::Stalled;
    }
    if view.room < block {
        return Demand::Wait;
    }
    let target = view.callback + reserve;
    if view.queued < target {
        return Demand::Render { note: note_waiting };
    }
    // A waiting note may bring one block forward, never more: a run of fast
    // notes cannot push the queue past the target and one block.
    if note_waiting && view.queued < target + block {
        return Demand::Render { note: true };
    }
    Demand::Wait
}

/// How fast the hosted sound dips when the ring runs dry, and comes back
/// when frames return: 64 frames (1.3 ms at 48 kHz) each way.
const DRY_RAMP_FRAMES: f32 = 64.0;

/// How many frames a wave that stops is carried on along its last slope
/// before it levels off; see [`Continuation`].
const CONTINUE_FRAMES: f32 = 16.0;

/// The gain at `phase` (0 to 1) of a fade: a raised cosine, whose slope is
/// zero at both ends, so a fade adds no corner where it starts or ends.
fn gain_at(phase: f32) -> f32 {
    if phase >= 1.0 {
        1.0
    } else if phase <= 0.0 {
        0.0
    } else {
        0.5 - 0.5 * (std::f32::consts::PI * phase).cos()
    }
}

/// A wave carried on past its last frame: it leaves that frame along the
/// slope it had and levels off over about [`CONTINUE_FRAMES`]
/// (x + d·T·(1 − e^(−k/T))), so neither its level nor its slope breaks where
/// the frames stop. Under a fading gain it sounds as the wave dying away.
#[derive(Clone, Copy, Default)]
struct Continuation {
    last: (f32, f32),
    slope: (f32, f32),
}

impl Continuation {
    fn from(previous: (f32, f32), last: (f32, f32)) -> Self {
        Self { last, slope: (last.0 - previous.0, last.1 - previous.1) }
    }

    /// The frame `k` frames after the last one (k ≥ 1).
    fn at(&self, k: f32) -> (f32, f32) {
        let along = CONTINUE_FRAMES * (1.0 - (-k / CONTINUE_FRAMES).exp());
        ((self.last.0 + self.slope.0 * along).clamp(-1.0, 1.0), (self.last.1 + self.slope.1 * along).clamp(-1.0, 1.0))
    }
}

/// The fade of a sound that stopped: the frames a flush skipped, then the
/// wave carried on, under a gain that falls from where the sound stood.
#[derive(Clone, Copy)]
struct FadeTail {
    frames: [(f32, f32); FADE_FRAMES],
    len: usize,
    pos: usize,
    /// The phase of the gain, falling by 1/[`FADE_FRAMES`] a frame; the tail ends at 0.
    phase: f32,
    after: Continuation,
    /// Frames carried on past the last skipped frame.
    carried: f32,
}

impl FadeTail {
    const EMPTY: Self = Self { frames: [(0.0, 0.0); FADE_FRAMES], len: 0, pos: 0, phase: 0.0, after: Continuation { last: (0.0, 0.0), slope: (0.0, 0.0) }, carried: 0.0 };

    fn running(&self) -> bool {
        self.phase > 0.0
    }

    fn next(&mut self) -> (f32, f32) {
        if !self.running() {
            return (0.0, 0.0);
        }
        let sample = if self.pos < self.len {
            self.pos += 1;
            self.frames[self.pos - 1]
        } else {
            self.carried += 1.0;
            self.after.at(self.carried)
        };
        self.phase -= 1.0 / FADE_FRAMES as f32;
        let gain = gain_at(self.phase);
        (sample.0 * gain, sample.1 * gain)
    }
}

/// The callback's own state: the last frames of the hosted sound, its level
/// while the ring runs dry and comes back, and the fades in progress. Owned
/// by the stream's callback alone.
pub(crate) struct HostedConsumer {
    epoch: u64,
    /// The last two frames the ring gave, before any gain.
    previous: (f32, f32),
    last: (f32, f32),
    /// The phase of the hosted sound's gain: 1 while frames come, falling
    /// while the ring is dry, rising when frames return.
    level: f32,
    /// Frames played since the ring ran dry; 0 while frames come.
    dry: f32,
    /// What a flush skipped, gathered before it becomes a fade.
    skipped: [(f32, f32); FADE_FRAMES],
    /// Two fades may overlap: a sound that stops while another fades.
    tails: [FadeTail; 2],
}

impl HostedConsumer {
    pub(crate) fn new() -> Self {
        Self {
            epoch: 0,
            previous: (0.0, 0.0),
            last: (0.0, 0.0),
            level: 1.0,
            dry: 0.0,
            skipped: [(0.0, 0.0); FADE_FRAMES],
            tails: [FadeTail::EMPTY; 2],
        }
    }

    /// Shapes what the ring gave in one pop: `popped` frames, then frames
    /// the ring lacked. While frames come they play as they are, at full
    /// level; when the ring runs dry the wave is carried on and dips to
    /// silence over [`DRY_RAMP_FRAMES`]; when frames return they rise from
    /// the level the dip reached. A shortfall is a dip, never a click.
    pub(crate) fn shape(&mut self, out: &mut [(f32, f32)], popped: usize) {
        let step = 1.0 / DRY_RAMP_FRAMES;
        let mut carried = Continuation::from(self.previous, self.last);
        for (index, frame) in out.iter_mut().enumerate() {
            let raw = if index < popped {
                self.previous = self.last;
                self.last = *frame;
                self.dry = 0.0;
                self.level = (self.level + step).min(1.0);
                carried = Continuation::from(self.previous, self.last);
                *frame
            } else {
                self.dry += 1.0;
                self.level = (self.level - step).max(0.0);
                carried.at(self.dry)
            };
            let gain = gain_at(self.level);
            *frame = (raw.0 * gain, raw.1 * gain);
        }
    }

    /// A flush ended the sound and skipped `skipped` frames (gathered in
    /// `self.skipped`): they fade out from the level the sound stood at,
    /// and the next sound rises from silence. With nothing skipped while a
    /// fade runs and nothing was heard since, that fade goes on as it is.
    fn sound_ends(&mut self, skipped: usize) {
        // Nothing skipped and nothing heard since the last flush (a fade running
        // goes on from where it stands), or nothing ever heard: nothing to fade.
        if skipped == 0 && (self.level == 0.0 || self.last == (0.0, 0.0) && self.previous == (0.0, 0.0)) {
            self.level = 0.0;
            return;
        }
        let (previous, last) = match skipped {
            0 => (self.previous, self.last),
            1 => (self.last, self.skipped[0]),
            n => (self.skipped[n - 2], self.skipped[n - 1]),
        };
        let slot = if !self.tails[0].running() {
            0
        } else if !self.tails[1].running() {
            1
        } else if self.tails[0].phase <= self.tails[1].phase {
            0
        } else {
            1
        };
        let tail = &mut self.tails[slot];
        tail.frames[..skipped].copy_from_slice(&self.skipped[..skipped]);
        tail.len = skipped;
        tail.pos = 0;
        tail.phase = self.level;
        tail.after = Continuation::from(previous, last);
        // With nothing skipped the wave goes on from where the dry stretch had carried it.
        tail.carried = if skipped == 0 { self.dry } else { 0.0 };
        self.level = 0.0;
        self.previous = (0.0, 0.0);
        self.last = (0.0, 0.0);
        self.dry = 0.0;
    }

    /// Adds the fades of hosted sounds that stopped to `out`.
    pub(crate) fn mix_fade(&mut self, out: &mut [(f32, f32)]) {
        if !self.tails.iter().any(FadeTail::running) {
            return;
        }
        for frame in out.iter_mut() {
            for tail in self.tails.iter_mut() {
                let sample = tail.next();
                frame.0 += sample.0;
                frame.1 += sample.1;
            }
        }
    }
}

fn clock() -> &'static Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now)
}

/// Nanoseconds on the monotonic clock since the ring's process started one.
pub(crate) fn now_ns() -> u64 {
    clock().elapsed().as_nanos() as u64
}

pub(crate) struct HostedAudioRing {
    /// One frame per cell: the left sample's bits high, the right's low.
    frames: Box<[AtomicU64]>,
    /// Frames popped since the start; written by the callback alone.
    head: AtomicU64,
    /// Frames pushed since the start; written only under `claim`.
    tail: AtomicU64,
    claim: AtomicBool,
    /// The current opening's serial; 0 while none.
    opening: AtomicU64,
    /// The last flush: its count (above bit 49), whether it fades (bit 48),
    /// and the position up to which queued frames are skipped (bits 0 to 47).
    flush: AtomicU64,
    /// The rate the stream runs at; 0 before it first started.
    stream_rate: AtomicU32,
    /// Callbacks ended since the start; the futex word a waiting hosted thread sleeps on.
    callbacks: AtomicU32,
    waiters: AtomicU32,
    /// When the last callback ended, by [`now_ns`]; 0 before the first.
    last_callback_ns: AtomicU64,
    /// Whether the hosted thread has flushed the queue for the stall in progress.
    stall_flushed: AtomicBool,
    starved: AtomicU64,
    /// The frames the stream's last callback took.
    last_pop: AtomicU64,
}

impl HostedAudioRing {
    pub(crate) fn new() -> Self {
        let _ = clock();
        Self {
            frames: (0..HOSTED_RING_FRAMES).map(|_| AtomicU64::new(0)).collect(),
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            claim: AtomicBool::new(false),
            opening: AtomicU64::new(0),
            flush: AtomicU64::new(0),
            stream_rate: AtomicU32::new(0),
            callbacks: AtomicU32::new(0),
            waiters: AtomicU32::new(0),
            last_callback_ns: AtomicU64::new(0),
            stall_flushed: AtomicBool::new(false),
            starved: AtomicU64::new(0),
            last_pop: AtomicU64::new(0),
        }
    }

    // ----- control side: opening, closing, the stream's restart -----

    /// Takes the claim, waiting for a push in progress to finish. Never
    /// called by the callback; a push holds the claim for one copy of at most
    /// 1,024 frames.
    fn hold_claim(&self) {
        while self.claim.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            std::thread::yield_now();
        }
    }

    /// Records a flush of every frame pushed so far; the caller holds the claim.
    fn record_flush(&self, fade: bool) {
        let epoch = (self.flush.load(Ordering::Relaxed) >> EPOCH_SHIFT).wrapping_add(1);
        let at = self.tail.load(Ordering::Relaxed) & POSITION_MASK;
        self.flush.store((epoch << EPOCH_SHIFT) | if fade { FADE_BIT } else { 0 } | at, Ordering::Release);
    }

    /// Makes `serial` the current opening. What an earlier opening queued
    /// is faded out; no frame it pushes from here on is queued.
    pub(crate) fn open(&self, serial: u64) {
        self.hold_claim();
        self.opening.store(serial, Ordering::Release);
        self.record_flush(true);
        self.claim.store(false, Ordering::Release);
    }

    /// Ends the current opening; what it queued is faded out. Nothing more
    /// when its sound has already ended ([`Self::end_sound`]).
    pub(crate) fn close(&self) {
        self.hold_claim();
        if self.opening.load(Ordering::Acquire) != 0 {
            self.opening.store(0, Ordering::Release);
            self.record_flush(true);
        }
        self.claim.store(false, Ordering::Release);
    }

    /// The sound of the opening `serial` ends now, before its synthesizer
    /// is closed: what it queued is faded out, and nothing it pushes later is
    /// queued. The hosted thread calls it before the release rounds it does
    /// not play, so that the stream fades the sound it still holds instead of
    /// running dry first.
    pub(crate) fn end_sound(&self, serial: u64) {
        self.hold_claim();
        if serial != 0 && self.opening.load(Ordering::Acquire) == serial {
            self.opening.store(0, Ordering::Release);
            self.record_flush(true);
        }
        self.claim.store(false, Ordering::Release);
    }

    /// The stream (re)started at `rate`: what was queued for the stream
    /// before is dropped, and pushes rendered at another rate are refused.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn stream_started(&self, rate: u32) {
        self.hold_claim();
        self.stream_rate.store(rate, Ordering::Release);
        self.last_callback_ns.store(0, Ordering::Release);
        self.record_flush(false);
        self.claim.store(false, Ordering::Release);
    }

    /// The rate the stream runs at; 0 before it first started.
    pub(crate) fn stream_rate(&self) -> u32 {
        self.stream_rate.load(Ordering::Acquire)
    }

    // ----- producer side: the hosted thread -----

    /// Queues one block for the opening `serial`, rendered at `rate`.
    /// Returns the position of its first frame. Never waits.
    pub(crate) fn push(&self, serial: u64, rate: u32, left: &[f32], right: &[f32]) -> Result<u64, PushRefusal> {
        let frames = left.len().min(right.len());
        if self.claim.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            return Err(PushRefusal::Busy);
        }
        let outcome = self.push_claimed(serial, rate, &left[..frames], &right[..frames]);
        self.claim.store(false, Ordering::Release);
        outcome
    }

    fn push_claimed(&self, serial: u64, rate: u32, left: &[f32], right: &[f32]) -> Result<u64, PushRefusal> {
        if serial == 0 || self.opening.load(Ordering::Acquire) != serial {
            return Err(PushRefusal::Gone);
        }
        if self.stream_rate.load(Ordering::Acquire) != rate {
            return Err(PushRefusal::Rate);
        }
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail - head + left.len() as u64 > HOSTED_RING_FRAMES as u64 {
            return Err(PushRefusal::Full);
        }
        for (offset, (l, r)) in left.iter().zip(right).enumerate() {
            let cell = ((tail + offset as u64) % HOSTED_RING_FRAMES as u64) as usize;
            self.frames[cell].store((u64::from(l.to_bits()) << 32) | u64::from(r.to_bits()), Ordering::Relaxed);
        }
        self.tail.store(tail + left.len() as u64, Ordering::Release);
        self.stall_flushed.store(false, Ordering::Relaxed);
        Ok(tail)
    }

    /// What the hosted thread of `serial`, rendering at `rate`, sees now.
    pub(crate) fn view(&self, serial: u64, rate: u32, now: u64) -> ProducerView {
        let tail = self.tail.load(Ordering::Acquire);
        let head = self.head.load(Ordering::Acquire);
        let flushed_to = self.flush.load(Ordering::Acquire) & POSITION_MASK;
        let last = self.last_callback_ns.load(Ordering::Acquire);
        ProducerView {
            current: serial != 0 && self.opening.load(Ordering::Acquire) == serial,
            rate_matches: self.stream_rate.load(Ordering::Acquire) == rate,
            queued: tail.saturating_sub(head.max(flushed_to)),
            room: (HOSTED_RING_FRAMES as u64).saturating_sub(tail.saturating_sub(head)),
            callback: self.last_pop.load(Ordering::Relaxed),
            since_callback_ns: if last == 0 { u64::MAX } else { now.saturating_sub(last) },
        }
    }

    /// The hosted thread found the stream stopped: what is queued is
    /// dropped, once per stall, so that it starts clean when callbacks come.
    pub(crate) fn flush_for_stall(&self, serial: u64) {
        if self.stall_flushed.load(Ordering::Relaxed) {
            return;
        }
        self.hold_claim();
        if self.opening.load(Ordering::Acquire) == serial {
            self.record_flush(false);
            self.stall_flushed.store(true, Ordering::Relaxed);
        }
        self.claim.store(false, Ordering::Release);
    }

    /// Callbacks ended so far; a waiter passes it to [`Self::wait_for_callback`].
    pub(crate) fn callbacks(&self) -> u32 {
        self.callbacks.load(Ordering::Acquire)
    }

    /// Sleeps until a callback after `seen` has ended, or `timeout_ns` has passed.
    pub(crate) fn wait_for_callback(&self, seen: u32, timeout_ns: u64) {
        self.waiters.fetch_add(1, Ordering::SeqCst);
        if self.callbacks.load(Ordering::SeqCst) == seen {
            futex::wait(&self.callbacks, seen, timeout_ns);
        }
        self.waiters.fetch_sub(1, Ordering::SeqCst);
    }

    // ----- consumer side: the stream's callback -----

    /// Applies a flush the callback has not yet seen: skips to its position
    /// and, for a flush that ends a sound, keeps what it skips to fade out.
    fn apply_flush(&self, consumer: &mut HostedConsumer, head: u64) -> u64 {
        let flush = self.flush.load(Ordering::Acquire);
        let epoch = flush >> EPOCH_SHIFT;
        if epoch == consumer.epoch {
            return head;
        }
        consumer.epoch = epoch;
        let at = flush & POSITION_MASK;
        if flush & FADE_BIT != 0 {
            let skipped = (at.saturating_sub(head) as usize).min(FADE_FRAMES);
            for offset in 0..skipped {
                let bits = self.frames[((head + offset as u64) % HOSTED_RING_FRAMES as u64) as usize].load(Ordering::Relaxed);
                consumer.skipped[offset] = (f32::from_bits((bits >> 32) as u32), f32::from_bits(bits as u32));
            }
            consumer.sound_ends(skipped);
        }
        head.max(at)
    }

    /// Consumer (the output stream's callback): fills `out` with the queued
    /// frames, and with silence where there are too few, as they are;
    /// [`HostedConsumer::shape`] then gives them their level. No allocation, no
    /// lock, no wait. The tail is read before the flush, so that a frame of
    /// the next opening seen here is behind a flush seen here too.
    pub(crate) fn pop_into(&self, consumer: &mut HostedConsumer, out: &mut [(f32, f32)]) -> PoppedFrames {
        let tail = self.tail.load(Ordering::Acquire);
        #[cfg(test)]
        tests::between_loads();
        let head = self.apply_flush(consumer, self.head.load(Ordering::Relaxed));
        let popped = (tail.saturating_sub(head) as usize).min(out.len());
        for (offset, frame) in out.iter_mut().enumerate() {
            *frame = if offset < popped {
                let bits = self.frames[((head + offset as u64) % HOSTED_RING_FRAMES as u64) as usize].load(Ordering::Relaxed);
                (f32::from_bits((bits >> 32) as u32), f32::from_bits(bits as u32))
            } else {
                (0.0, 0.0)
            };
        }
        self.head.store(head + popped as u64, Ordering::Release);
        let starved = out.len() - popped;
        self.starved.fetch_add(starved as u64, Ordering::Relaxed);
        PoppedFrames { first: head, popped, starved }
    }

    /// Consumer, while no hosted synthesizer plays: applies any flush (so
    /// that a fade starts) and drops whatever is queued.
    pub(crate) fn discard(&self, consumer: &mut HostedConsumer) {
        let tail = self.tail.load(Ordering::Acquire);
        let head = self.apply_flush(consumer, self.head.load(Ordering::Relaxed));
        self.head.store(head.max(tail), Ordering::Release);
    }

    /// Consumer, at the end of each callback of `frames` frames: tells a
    /// waiting hosted thread. The wake is one atomic add and, only when a
    /// thread sleeps, one futex wake, which never blocks.
    pub(crate) fn callback_ended(&self, frames: usize, now: u64) {
        self.last_pop.store(frames as u64, Ordering::Relaxed);
        self.last_callback_ns.store(now.max(1), Ordering::Release);
        self.callbacks.fetch_add(1, Ordering::SeqCst);
        if self.waiters.load(Ordering::SeqCst) > 0 {
            futex::wake(&self.callbacks);
        }
    }

    /// Frames pushed and not yet played, flushed ones not counted.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn queued(&self) -> u64 {
        let flushed_to = self.flush.load(Ordering::Acquire) & POSITION_MASK;
        self.tail.load(Ordering::Acquire).saturating_sub(self.head.load(Ordering::Acquire).max(flushed_to))
    }

    /// Frames the stream lacked since the ring was made.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn starved_frames(&self) -> u64 {
        self.starved.load(Ordering::Relaxed)
    }
}

#[cfg(any(target_os = "android", target_os = "linux"))]
mod futex {
    use std::sync::atomic::AtomicU32;

    pub(super) fn wait(word: &AtomicU32, expected: u32, timeout_ns: u64) {
        let timeout = libc::timespec {
            tv_sec: (timeout_ns / 1_000_000_000) as libc::time_t,
            tv_nsec: (timeout_ns % 1_000_000_000) as libc::c_long,
        };
        // SAFETY: the word outlives the call; a relative timeout is passed by pointer.
        unsafe {
            libc::syscall(libc::SYS_futex, word.as_ptr(), libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG, expected, &timeout as *const libc::timespec);
        }
    }

    pub(super) fn wake(word: &AtomicU32) {
        // SAFETY: the word is valid; a wake never blocks.
        unsafe {
            libc::syscall(libc::SYS_futex, word.as_ptr(), libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG, i32::MAX);
        }
    }
}

/// Elsewhere (the host's tests) a waiter checks the word every 100 µs.
#[cfg(not(any(target_os = "android", target_os = "linux")))]
mod futex {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    pub(super) fn wait(word: &AtomicU32, expected: u32, timeout_ns: u64) {
        let deadline = Instant::now() + Duration::from_nanos(timeout_ns);
        while word.load(Ordering::Acquire) == expected && Instant::now() < deadline {
            std::thread::sleep(Duration::from_micros(100));
        }
    }

    pub(super) fn wake(_word: &AtomicU32) {}
}

#[cfg(test)]
#[path = "hosted_audio_tests.rs"]
mod tests;
