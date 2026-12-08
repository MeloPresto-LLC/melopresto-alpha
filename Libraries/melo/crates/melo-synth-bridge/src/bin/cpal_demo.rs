//! Runnable seam demo: `cargo run -p melo-synth-bridge --features cpal --bin melo-cpal-demo`
//!
//! Plays a short phrase through the test oscillator (`melo-test-oscillator`) → cpal → CoreAudio so you can *hear*
//! the prototype. Run it on the Mac (the sandbox has no audio device). Make sure your
//! output volume is up.

fn main() {
    if let Err(e) = melo_synth_bridge::run_demo() {
        eprintln!("melo-cpal-demo error: {e}");
        std::process::exit(1);
    }
}
