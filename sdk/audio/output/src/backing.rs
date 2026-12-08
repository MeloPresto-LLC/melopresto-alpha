// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Bounded preparation of recorded accompaniment; never used by the device callback.
use std::{
    collections::VecDeque,
    io::{Read, Write},
};
use timestretch::{stretch::phase_vocoder::PhaseVocoder, PhaseLockingMode, WindowType};

fn read_frame(input: &mut impl Read) -> Result<Option<[f32; 2]>, String> {
    let mut bytes = [0u8; 8];
    let mut n = 0;
    while n < bytes.len() {
        match input.read(&mut bytes[n..]) {
            Ok(0) if n == 0 => return Ok(None),
            Ok(0) => return Err("Truncated stereo backing frame".into()),
            Ok(count) => n += count,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let frame = [
        f32::from_le_bytes(bytes[..4].try_into().unwrap()),
        f32::from_le_bytes(bytes[4..].try_into().unwrap()),
    ];
    if frame.iter().any(|x| !x.is_finite()) {
        return Err("Backing contains non-finite samples".into());
    }
    Ok(Some(frame))
}
fn write_frame(output: &mut impl Write, frame: [f32; 2]) -> Result<(), String> {
    if frame.iter().any(|x| !x.is_finite()) {
        return Err("Stretched backing contains non-finite samples".into());
    }
    for sample in frame {
        output
            .write_all(&sample.to_le_bytes())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Streams stereo float samples with an exact source-to-output time mapping.
/// FFT windows and the two channel histories remain bounded by sample rate.
/// At normal speed the samples pass through bit-for-bit. Slower preparation
/// uses the upstream phase vocoder on reversible mid/side channel signals.
fn stretch_pcm(
    mut input: impl Read,
    mut output: impl Write,
    rate: u32,
    speed: u16,
    cancelled: &impl Fn() -> bool,
) -> Result<u64, String> {
    if !(500..=1000).contains(&speed) || !(8000..=384000).contains(&rate) {
        return Err("Invalid backing preparation rate or speed".into());
    }
    if cancelled() {
        return Err("Audio preparation cancelled".into());
    }
    if speed == 1000 {
        let mut frames = 0;
        while let Some(frame) = read_frame(&mut input)? {
            if frames % 4096 == 0 && cancelled() {
                return Err("Audio preparation cancelled".into());
            }
            write_frame(&mut output, frame)?;
            frames += 1;
        }
        return Ok(frames);
    }
    let fft = 1usize << (f64::from(rate) / 48000.0 * 1024.0).log2().round() as u32;
    let hop = fft / 8;
    let ratio = 1000.0 / f64::from(speed);
    let mut engines: Vec<_> = (0..2)
        .map(|_| {
            let mut pv = PhaseVocoder::with_options(
                fft,
                hop,
                ratio,
                rate,
                0.0,
                WindowType::Hann,
                PhaseLockingMode::Identity,
            );
            pv.reserve_streaming_capacity(fft, 2.0);
            pv
        })
        .collect();
    let mut first = Vec::with_capacity(fft / 2);
    while first.len() < fft / 2 {
        match read_frame(&mut input)? {
            Some(frame) => first.push(frame),
            None => break,
        }
    }
    if first.is_empty() {
        return Ok(0);
    }
    let mut pending: VecDeque<_> = first.iter().rev().chain(first.iter()).copied().collect();
    let mut received = first.len() as u64;
    let mut skip = (first.len() as f64 * ratio).round() as usize;
    let mut channels = [vec![0.0; fft], vec![0.0; fft]];
    let mut chunks = [Vec::with_capacity(fft * 4), Vec::with_capacity(fft * 4)];
    let mut written = 0u64;
    let mut eof = false;
    let mut remaining_padding = 0;
    loop {
        if cancelled() {
            return Err("Audio preparation cancelled".into());
        }
        while pending.len() < fft {
            if !eof {
                if let Some(frame) = read_frame(&mut input)? {
                    pending.push_back(frame);
                    received += 1;
                    continue;
                }
                eof = true;
                remaining_padding = fft * 2;
            }
            if remaining_padding == 0 {
                break;
            }
            pending.push_back([0.0; 2]);
            remaining_padding -= 1;
        }
        if pending.len() < fft {
            break;
        }
        for (i, frame) in pending.iter().take(fft).enumerate() {
            channels[0][i] = (frame[0] + frame[1]) * 0.5;
            channels[1][i] = (frame[0] - frame[1]) * 0.5;
        }
        for ch in 0..2 {
            engines[ch]
                .process_streaming_into(&channels[ch], &mut chunks[ch])
                .map_err(|e| e.to_string())?;
        }
        if chunks[0].len() != chunks[1].len() {
            return Err("Backing channel clocks disagree".into());
        }
        let target = (received * 1000 + u64::from(speed) / 2) / u64::from(speed);
        for (mid, side) in chunks[0].iter().zip(&chunks[1]) {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            if eof && written == target {
                return Ok(written);
            }
            write_frame(&mut output, [mid + side, mid - side])?;
            written += 1;
        }
        pending.drain(..hop);
    }
    let target = (received * 1000 + u64::from(speed) / 2) / u64::from(speed);
    if written != target {
        return Err("Backing stretcher did not complete the source timeline".into());
    }
    Ok(written)
}

use melo_audio_contracts::{AudioPlan, RecordedBacking};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions,
    io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};
use timestretch::core::resample::{SincInterpTable, StreamingSincResampler};
static NEXT_BACKING: AtomicU64 = AtomicU64::new(1);
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn scratch(parent: &Path) -> Result<(Scratch, File), String> {
    let path = parent.join(format!(
        ".melo-backing-{}-{}",
        std::process::id(),
        NEXT_BACKING.fetch_add(1, Ordering::Relaxed)
    ));
    let file = File::options()
        .write(true)
        .read(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    Ok((Scratch(path), file))
}
fn verified_copy(
    root: &Path,
    asset: &RecordedBacking,
    parent: &Path,
    cancelled: &impl Fn() -> bool,
) -> Result<(Scratch, File), String> {
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let source = fs::canonicalize(root.join(&asset.relative_path))
        .map_err(|e| format!("Missing backing {}: {e}", asset.relative_path))?;
    if !source.starts_with(&root) {
        return Err("Backing must stay inside its song folder".into());
    }
    let mut input = File::open(source).map_err(|e| e.to_string())?;
    let metadata = input.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > 512 * 1024 * 1024 {
        return Err("Backing exceeds the 512 MiB asset limit".into());
    }
    let (temporary, mut copy) = scratch(parent)?;
    let mut buffer = [0u8; 65536];
    let mut total = 0u64;
    let mut hash = Sha256::new();
    loop {
        if cancelled() {
            return Err("Audio preparation cancelled".into());
        }
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > 512 * 1024 * 1024 {
            return Err("Backing grew beyond the asset limit".into());
        }
        hash.update(&buffer[..count]);
        copy.write_all(&buffer[..count])
            .map_err(|e| e.to_string())?;
    }
    if format!("{:x}", hash.finalize()) != asset.sha256 {
        return Err(format!(
            "Backing checksum does not match: {}",
            asset.relative_path
        ));
    }
    copy.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    Ok((temporary, copy))
}

/// Decodes WAV/PCM and OGG/Vorbis with gapless packet trimming. Resampling
/// changes the sample rate only; the separate stretch stage changes tempo.
fn decode_pcm(
    input: File,
    mut output: impl Write,
    rate: u32,
    cancelled: &impl Fn() -> bool,
) -> Result<u64, String> {
    let stream = MediaSourceStream::new(Box::new(input), Default::default());
    let options = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let mut format = symphonia::default::get_probe()
        .format(&Hint::new(), stream, &options, &MetadataOptions::default())
        .map_err(|e| e.to_string())?
        .format;
    let track = format
        .default_track()
        .ok_or("Backing contains no audio track")?;
    let id = track.id;
    let source_rate = track
        .codec_params
        .sample_rate
        .ok_or("Backing sample rate is missing")?;
    let declared_frames = track.codec_params.n_frames;
    let channel_count = track
        .codec_params
        .channels
        .ok_or("Backing channels are missing")?
        .count();
    let step = f64::from(source_rate) / f64::from(rate);
    if !(8000..=384000).contains(&source_rate)
        || !(8000..=384000).contains(&rate)
        || !(1..=2).contains(&channel_count)
        || !(0.02..=4.0).contains(&step)
    {
        return Err(
            "Backing requires mono/stereo audio and at most 4:1 sample-rate conversion".into(),
        );
    }
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions { verify: true })
        .map_err(|e| e.to_string())?;
    let table = SincInterpTable::new_stream_default();
    let mut resamplers = [
        StreamingSincResampler::new(table.clone()),
        StreamingSincResampler::new(table),
    ];
    let mut input_channels = [Vec::with_capacity(4096), Vec::with_capacity(4096)];
    let capacity = (4096.0 / step).ceil() as usize + 4096;
    let mut output_channels = [Vec::with_capacity(capacity), Vec::with_capacity(capacity)];
    let mut received = 0u64;
    let mut written = 0u64;
    loop {
        if cancelled() {
            return Err("Audio preparation cancelled".into());
        }
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("Backing container error: {e}")),
        };
        if packet.track_id() != id {
            continue;
        }
        let audio = decoder
            .decode(&packet)
            .map_err(|e| format!("Backing decode error: {e}"))?;
        if audio.spec().rate != source_rate
            || audio.spec().channels.count() != channel_count
            || audio.capacity() > 65536
        {
            return Err("Backing changes format or exceeds packet bounds".into());
        }
        let mut converted = SampleBuffer::<f32>::new(audio.capacity() as u64, *audio.spec());
        converted.copy_interleaved_ref(audio);
        for block in converted.samples().chunks(4096 * channel_count) {
            let frames = block.len() / channel_count;
            received += frames as u64;
            if received > u64::from(source_rate) * 86400 {
                return Err("Backing exceeds 24 hours".into());
            }
            for channel in &mut input_channels {
                channel.clear();
            }
            for frame in block.chunks_exact(channel_count) {
                if frame.iter().any(|x| !x.is_finite()) {
                    return Err("Backing contains non-finite samples".into());
                }
                input_channels[0].push(frame[0]);
                input_channels[1].push(frame[channel_count - 1]);
            }
            if source_rate == rate {
                for (l, r) in input_channels[0].iter().zip(&input_channels[1]) {
                    write_frame(&mut output, [*l, *r])?;
                    written += 1;
                }
            } else {
                for ch in 0..2 {
                    resamplers[ch]
                        .process_into(&input_channels[ch], step, &mut output_channels[ch])
                        .map_err(|e| e.to_string())?;
                }
                if output_channels[0].len() != output_channels[1].len() {
                    return Err("Resampled backing channel clocks disagree".into());
                }
                for (l, r) in output_channels[0].iter().zip(&output_channels[1]) {
                    write_frame(&mut output, [*l, *r])?;
                    written += 1;
                }
            }
        }
    }
    if received == 0 {
        return Err("Backing contains no decoded audio".into());
    }
    if declared_frames.is_some_and(|frames| frames != received) {
        return Err("Backing frame count does not match the container".into());
    }
    let target = (received * u64::from(rate) + u64::from(source_rate) / 2) / u64::from(source_rate);
    if source_rate != rate {
        for ch in 0..2 {
            resamplers[ch]
                .flush_into(step, &mut output_channels[ch])
                .map_err(|e| e.to_string())?;
        }
        for (l, r) in output_channels[0].iter().zip(&output_channels[1]) {
            if written == target {
                break;
            }
            write_frame(&mut output, [*l, *r])?;
            written += 1;
        }
    }
    if written != target {
        return Err("Decoded backing did not complete the source timeline".into());
    }
    if decoder.finalize().verify_ok == Some(false) {
        return Err("Backing decoder integrity verification failed".into());
    }
    Ok(written)
}

struct PreparedAsset {
    file: BufReader<File>,
    _temporary: Scratch,
    frames: u64,
    start: i64,
    cursor: u64,
}
pub(crate) struct BackingMix {
    assets: Vec<PreparedAsset>,
    count_in: i64,
}
impl BackingMix {
    pub(crate) fn prepare(
        plan: &AudioPlan,
        root: Option<&Path>,
        parent: &Path,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self, String> {
        let mut assets = Vec::new();
        for asset in &plan.backing {
            let (verified_path, verified) = verified_copy(
                root.ok_or("Recorded backing requires the song folder")?,
                asset,
                parent,
                cancelled,
            )?;
            let (decoded_path, decoded) = scratch(parent)?;
            let mut decoded = BufWriter::new(decoded);
            decode_pcm(verified, &mut decoded, plan.sample_rate as u32, cancelled)?;
            decoded.flush().map_err(|e| e.to_string())?;
            drop(decoded);
            drop(verified_path);
            let (stretched_path, stretched) = scratch(parent)?;
            let mut stretched = BufWriter::new(stretched);
            let frames = stretch_pcm(
                BufReader::new(File::open(&decoded_path.0).map_err(|e| e.to_string())?),
                &mut stretched,
                plan.sample_rate as u32,
                asset.speed_milli,
                cancelled,
            )?;
            stretched.flush().map_err(|e| e.to_string())?;
            drop(stretched);
            drop(decoded_path);
            assets.push(PreparedAsset {
                file: BufReader::new(File::open(&stretched_path.0).map_err(|e| e.to_string())?),
                _temporary: stretched_path,
                frames,
                start: asset.start_frame,
                cursor: 0,
            });
        }
        Ok(Self {
            assets,
            count_in: plan.count_in_frames,
        })
    }
    pub(crate) fn mix(&mut self, position: i64, samples: &mut [f32]) -> Result<(), String> {
        if samples.len() % 2 != 0 {
            return Err("Invalid backing mix block".into());
        }
        let end = position + samples.len() as i64 / 2;
        for asset in &mut self.assets {
            let from = position.max(self.count_in).max(asset.start);
            if from >= end {
                continue;
            }
            let source = (from - asset.start) as u64;
            if source >= asset.frames {
                continue;
            }
            if asset.cursor != source {
                asset
                    .file
                    .seek(SeekFrom::Start(source * 8))
                    .map_err(|e| e.to_string())?;
                asset.cursor = source;
            }
            let frames = ((end - from) as u64).min(asset.frames - source);
            for frame in 0..frames {
                let value = read_frame(&mut asset.file)?.ok_or("Prepared backing was truncated")?;
                let at = ((from - position) as u64 + frame) as usize * 2;
                samples[at] += value[0];
                samples[at + 1] += value[1];
                asset.cursor += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    const RATE: u32 = 48000;
    fn pcm(samples: impl Iterator<Item = [f32; 2]>) -> Vec<u8> {
        samples
            .flat_map(|v| v.into_iter().flat_map(f32::to_le_bytes))
            .collect()
    }
    fn decoded(bytes: &[u8]) -> Vec<[f32; 2]> {
        bytes
            .chunks_exact(8)
            .map(|b| {
                [
                    f32::from_le_bytes(b[..4].try_into().unwrap()),
                    f32::from_le_bytes(b[4..].try_into().unwrap()),
                ]
            })
            .collect()
    }

    fn tone_power(samples: &[[f32; 2]], channel: usize, hz: f64) -> f64 {
        let mut re = 0.0;
        let mut im = 0.0;
        let window = &samples[RATE as usize..RATE as usize * 3];
        for (i, x) in window.iter().enumerate() {
            let phase = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
            let taper =
                0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (window.len() - 1) as f64).cos();
            re += f64::from(x[channel]) * taper * phase.cos();
            im += f64::from(x[channel]) * taper * phase.sin();
        }
        re * re + im * im
    }
    #[test]
    fn recorded_backing_ogg_decoding_resampling_and_stretch_preserve_both_pitches() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/backing-tones.ogg");
        let mut bytes = Vec::new();
        // The native Vorbis encoder declares 176448 source frames (48 frames
        // of encoder padding); ffprobe independently confirms that granule.
        assert_eq!(
            decode_pcm(File::open(fixture).unwrap(), &mut bytes, RATE, &|| false).unwrap(),
            192052
        );
        for speed in [500, 750, 1000] {
            let mut out = Vec::new();
            stretch_pcm(Cursor::new(&bytes), &mut out, RATE, speed, &|| false).unwrap();
            let samples = decoded(&out);
            for (channel, hz) in [(0, 82.406889), (1, 329.627563)] {
                let peak = (-16..=16)
                    .map(|i| hz * 2f64.powf(i as f64 / 1200.0))
                    .max_by(|a, b| {
                        tone_power(&samples, channel, *a)
                            .total_cmp(&tone_power(&samples, channel, *b))
                    })
                    .unwrap();
                assert!(
                    (1200.0 * (peak / hz).log2()).abs() <= 5.1,
                    "speed {speed}, channel {channel}, expected {hz}, measured {peak}"
                );
                assert!(
                    tone_power(&samples, channel, hz) > 1000.0,
                    "The expected tone must be present, not silence"
                );
                let other = if channel == 0 { 329.627563 } else { 82.406889 };
                assert!(tone_power(&samples,channel,hz)>tone_power(&samples,channel,other)*100.0,"speed {speed}, channel {channel}: unintended opposite-channel tone exceeds -20 dB");
            }
        }
    }
    fn wav_constant(frames: u32, rate: u32, value: i16) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + frames * 4).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * 4).to_le_bytes());
        out.extend(4u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend((frames * 4).to_le_bytes());
        for _ in 0..frames {
            out.extend(value.to_le_bytes());
            out.extend((-value).to_le_bytes());
        }
        out
    }
    #[test]
    fn recorded_backing_verified_wav_mix_honors_count_in_offsets_and_cleanup() {
        let directory = std::env::temp_dir().join(format!(
            "melo-backing-test-{}-{}",
            std::process::id(),
            NEXT_BACKING.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        let wav = wav_constant(9600, RATE, 8192);
        fs::write(directory.join("tone.wav"), &wav).unwrap();
        let mut plan:AudioPlan=serde_json::from_value(serde_json::json!({"sample_rate":RATE,"duration_frames":24000,"count_in_frames":4800,"events":[],"backing":[{"relative_path":"tone.wav","sha256":format!("{:x}",Sha256::digest(&wav)),"start_frame":2400,"speed_milli":1000}]})).unwrap();
        plan.validate().unwrap();
        {
            let mut mix =
                BackingMix::prepare(&plan, Some(&directory), &directory, &|| false).unwrap();
            let mut out = vec![0.1; 24000 * 2];
            for (block, samples) in out.chunks_mut(512).enumerate() {
                mix.mix((block * 256) as i64, samples).unwrap();
            }
            assert!(
                out[..4800 * 2].iter().all(|x| *x == 0.1),
                "Count-in must not leak clipped backing"
            );
            for frame in out[4800 * 2..12000 * 2].chunks_exact(2) {
                assert!((frame[0] - 0.35).abs() < 1e-6);
                assert!((frame[1] + 0.15).abs() < 1e-6);
            }
            assert!(out[12000 * 2..].iter().all(|x| *x == 0.1));
        }
        assert_eq!(
            fs::read_dir(&directory).unwrap().count(),
            1,
            "Preparation scratch files must be released"
        );
        plan.backing[0].sha256 = "0".repeat(64);
        assert!(
            BackingMix::prepare(&plan, Some(&directory), &directory, &|| false)
                .err()
                .unwrap()
                .contains("checksum")
        );
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        assert!(BackingMix::prepare(&plan, None, &directory, &|| false).is_err());
        fs::remove_file(directory.join("tone.wav")).unwrap();
        fs::remove_dir(directory).unwrap();
    }
    #[test]
    fn recorded_backing_identity_short_tail_and_invalid_input() {
        for frames in [0, 1, 37, 1025, 9001] {
            let input = pcm((0..frames).map(|i| [(i as f32 * 0.1).sin(), (i as f32 * 0.2).cos()]));
            let mut output = Vec::new();
            assert_eq!(
                stretch_pcm(Cursor::new(&input), &mut output, RATE, 1000, &|| false).unwrap(),
                frames
            );
            assert_eq!(output, input);
            for speed in [500, 750, 999] {
                let mut output = Vec::new();
                let count =
                    stretch_pcm(Cursor::new(&input), &mut output, RATE, speed, &|| false).unwrap();
                assert_eq!(
                    count,
                    (frames * 1000 + u64::from(speed) / 2) / u64::from(speed)
                );
                assert_eq!(output.len(), count as usize * 8);
                assert!(decoded(&output).iter().flatten().all(|x| x.is_finite()));
            }
        }
        assert!(stretch_pcm(Cursor::new([0u8; 7]), &mut Vec::new(), RATE, 750, &|| false).is_err());
        assert!(stretch_pcm(
            Cursor::new(pcm(std::iter::once([f32::NAN, 0.0]))),
            &mut Vec::new(),
            RATE,
            1000,
            &|| false
        )
        .is_err());
        assert!(stretch_pcm(Cursor::new([0u8; 8]), &mut Vec::new(), RATE, 499, &|| false).is_err());
        assert!(stretch_pcm(Cursor::new([0u8; 8]), &mut Vec::new(), RATE, 750, &|| true).is_err());
    }
    #[test]
    fn recorded_backing_transients_remain_aligned_at_half_and_three_quarter_speed() {
        let input = pcm((0..RATE * 4).map(|i| {
            let t = f64::from(i) / f64::from(RATE);
            let x = [0.5, 1.5, 2.5, 3.5]
                .iter()
                .map(|at| (-((t - at) / 0.002).powi(2)).exp())
                .sum::<f64>() as f32
                * 0.5;
            [x, -0.5 * x]
        }));
        for speed in [500, 750] {
            let mut bytes = Vec::new();
            stretch_pcm(Cursor::new(&input), &mut bytes, RATE, speed, &|| false).unwrap();
            let samples = decoded(&bytes);
            for at in [0.5, 1.5, 2.5, 3.5] {
                let expected = at * 1000.0 / f64::from(speed);
                let start = ((expected - 0.1) * f64::from(RATE)) as usize;
                let end = ((expected + 0.1) * f64::from(RATE)) as usize;
                let peak = (start..end)
                    .max_by(|a, b| samples[*a][0].abs().total_cmp(&samples[*b][0].abs()))
                    .unwrap();
                assert!((peak as f64 / f64::from(RATE) - expected).abs() < 0.020);
            }
        }
    }
}
