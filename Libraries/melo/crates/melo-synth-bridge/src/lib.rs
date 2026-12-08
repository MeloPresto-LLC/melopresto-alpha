//! `melo-synth-bridge` — platform audio hosts over `melo-api`.
//!
//! The DSP lives in the Kernel and is platform-agnostic; this crate reaches it
//! only through `melo-api` (`DEP-006`). This crate owns the
//! *wiring* — the part `Libraries.md` §3.3 deliberately keeps out of the core because
//! "how bytes get to the speaker" differs per platform. The first host is the desktop
//! **cpal** host (this file, behind the `cpal` feature).
//!
//! ## Why cpal is the most stack-aligned Mac host
//! cpal is a pure-Rust cross-platform audio I/O library whose backend is **CoreAudio**
//! on macOS/iOS and **Oboe/AAudio** on Android. So the *same* host code prototyped here
//! on the Mac also compiles for the Android target (cpal → Oboe), and the synthesis core
//! underneath is byte-identical on both. Oboe itself is Android-only and cannot run on the
//! Mac; cpal is the substitution that keeps the prototype aligned with the phone rather
//! than diverging from it.
//!
//! The iOS/Android *production* apps may later swap this for a hand-written AVAudioEngine /
//! direct-Oboe callback (per `Libraries.md` §4.2 / §4.3); either way they render through
//! the same `melo-api` front door.

/// MeloPresto Synth: the typed C ABI over the MeloPresto engine for plug-in shells
/// (`include/melo_synth_abi.h`), built on `melo-api`.
/// Writes the Kernel's lattice note-expression bounds into four optional
/// caller-owned out-pointers; both VST3 hosts export it under their own
/// C symbol. `ptr::write` avoids forming references over possibly
/// uninitialized out-param memory.
///
/// # Safety
/// Each pointer must be null or valid for writes of one `i32`.
pub(crate) unsafe fn write_lattice_bounds(
    nper_min: *mut i32,
    nper_max: *mut i32,
    ngen_min: *mut i32,
    ngen_max: *mut i32,
) {
    let b = melo_vst3::lattice_note_expression_bounds();
    unsafe {
        if !nper_min.is_null() {
            nper_min.write(b.nPer_min);
        }
        if !nper_max.is_null() {
            nper_max.write(b.nPer_max);
        }
        if !ngen_min.is_null() {
            ngen_min.write(b.nGen_min);
        }
        if !ngen_max.is_null() {
            ngen_max.write(b.nGen_max);
        }
    }
}

pub mod melo_synth;


#[cfg(feature = "cpal")]
pub use host::run_demo;

#[cfg(feature = "cpal")]
mod host {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use melo_test_oscillator::{Synth, Waveform};
    use std::sync::mpsc::{self, Receiver};
    use std::time::Duration;

    /// Control events sent from the main thread to the audio callback.
    enum Event {
        NoteOn { freq: f32, vel: f32 },
        NoteOff { freq: f32 },
        AllOff,
    }

    /// Open the default output device, start a stream driven by the test oscillator
    /// (`melo_test_oscillator::Synth`),
    /// and play a short demo (Do–Mi–So–Do' arpeggio, then a Do-major triad) to prove
    /// the touch/note → `process()` → CoreAudio seam end-to-end.
    pub fn run_demo() -> Result<(), Box<dyn std::error::Error>> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("no default output device found")?;
        println!(
            "Output device: {}",
            device.name().unwrap_or_else(|_| "<unknown>".into())
        );

        let supported = device.default_output_config()?;
        println!(
            "Default config: {} Hz, {} ch, {:?}",
            supported.sample_rate().0,
            supported.channels(),
            supported.sample_format()
        );
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();

        let (tx, rx) = mpsc::channel::<Event>();
        let stream = match sample_format {
            cpal::SampleFormat::F32 => build_stream::<f32>(&device, &config, rx)?,
            cpal::SampleFormat::I16 => build_stream::<i16>(&device, &config, rx)?,
            cpal::SampleFormat::U16 => build_stream::<u16>(&device, &config, rx)?,
            other => return Err(format!("unsupported sample format: {other:?}").into()),
        };
        stream.play()?;

        // NOTE: these are placeholder Hz at the *audio boundary*. Real pitch will come
        // from dt-tuning (lattice → cents → Hz); the core never sees 12-TET (Libraries.md §1.3).
        let arp = [261.63_f32, 329.63, 392.00, 523.25]; // Do  Mi  So  Do'

        println!("Playing Do–Mi–So–Do' …");
        for &f in &arp {
            tx.send(Event::NoteOn { freq: f, vel: 0.9 })?;
            std::thread::sleep(Duration::from_millis(320));
            tx.send(Event::NoteOff { freq: f })?;
            std::thread::sleep(Duration::from_millis(60));
        }

        println!("Playing Do-major triad …");
        for &f in &arp[..3] {
            tx.send(Event::NoteOn { freq: f, vel: 0.7 })?;
        }
        std::thread::sleep(Duration::from_millis(1200));
        tx.send(Event::AllOff)?;
        std::thread::sleep(Duration::from_millis(700)); // let the release ring out

        println!("Done.");
        Ok(())
    }

    /// Build an output stream for sample type `T`, owning the test oscillator on the audio thread.
    fn build_stream<T>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        rx: Receiver<Event>,
    ) -> Result<cpal::Stream, Box<dyn std::error::Error>>
    where
        T: cpal::SizedSample + cpal::FromSample<f32> + Send + 'static,
    {
        let channels = config.channels as usize;
        let sample_rate = config.sample_rate.0 as f32;

        let mut synth = Synth::new();
        synth.set_waveform(Waveform::Triangle); // a little warmth vs. a bare sine

        /// On x86, treat inaudibly tiny (denormal) floats as zero on this audio
        /// thread: denormal arithmetic runs ~100x slower on Intel/AMD hardware and
        /// every note's fade-out passes through that range for hundreds of
        /// milliseconds per fast partial. The threshold sits ~600 dB below hearing,
        /// so the rounding is inaudible by construction; ARM handles denormals at
        /// full hardware speed, so this compiles to nothing there. Cheap enough to
        /// call per block, which also survives callback-thread migration.
        #[inline]
        fn flush_denormals_on_this_thread() {
            #[cfg(target_arch = "x86_64")]
            // SAFETY: sets the FTZ and DAZ bits of this thread's MXCSR float-control
            // register; the only effect is denormal rounding on this thread.
            unsafe {
                use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
                _mm_setcsr(_mm_getcsr() | 0x8040);
            }
        }

        let err_fn = |err| eprintln!("audio stream error: {err}");

        let stream = device.build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                flush_denormals_on_this_thread();
                // Drain control events. `try_recv` never blocks the audio thread.
                // Production will use an SPSC ring (e.g. `rtrb`); mpsc is a demo simplification.
                while let Ok(ev) = rx.try_recv() {
                    match ev {
                        Event::NoteOn { freq, vel } => {
                            synth.note_on(freq, vel);
                        }
                        Event::NoteOff { freq } => synth.note_off_freq(freq),
                        Event::AllOff => synth.all_notes_off(),
                    }
                }
                // Fan the mono synth out across the device's channels.
                for frame in data.chunks_mut(channels) {
                    let value = T::from_sample(synth.tick(sample_rate));
                    for out in frame.iter_mut() {
                        *out = value;
                    }
                }
            },
            err_fn,
            None,
        )?;
        Ok(stream)
    }
}
