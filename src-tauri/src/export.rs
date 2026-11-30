//! Offline rendering: runs the same sequencer as live playback, faster than
//! real time, and writes the result to disk.

use crate::project::{Project, PATTERNS, STEPS};
use crate::sequencer::{Mode, Sequencer, Snapshot};
use crate::sounds::SoundBank;
use std::path::Path;
use std::sync::Arc;

pub const EXPORT_SAMPLE_RATE: u32 = 44_100;
/// Long enough for slow synth fade-outs, echoes and reverb to die away.
const TAIL_SECONDS: f64 = 3.0;
/// How many more seconds an export may add while something is still ringing.
const LONGEST_EXTRA_TAIL: usize = 12;

/// What to render: one pattern repeated, or the whole song once.
#[derive(Clone, Copy, Debug)]
pub enum What {
    Pattern { pattern: usize, loops: u32 },
    Song,
}

/// Renders the music plus a short tail, so the last sounds fade out instead
/// of being cut off. Returns interleaved stereo samples.
pub fn render(project: &Project, what: What) -> Vec<f32> {
    let sr = EXPORT_SAMPLE_RATE as f64;
    let bank = Arc::new(SoundBank::new(sr as f32));
    // Tracks played by a plugin get a copy of that plugin, loaded just for this render.
    // It is declared before the sequencer so that the sequencer lets go of the plugins first.
    let mut offline = crate::plugins::Offline::new(project, sr as f32);
    for problem in &offline.problems {
        eprintln!("export: {problem}");
    }
    let mut sequencer = Sequencer::new(bank, sr as f32, Box::new(Snapshot::from(project)));
    for (id, instrument) in offline.instruments.drain(..) {
        sequencer.set_external(id, Some(instrument));
    }
    for (id, effect) in offline.effects.drain(..) {
        sequencer.set_effect(id, Some(effect));
    }
    let (mode, bars) = match what {
        What::Pattern { pattern, loops } => {
            (Mode::Loop(pattern), loops as usize * project.pattern_bars[pattern.min(PATTERNS - 1)] as usize)
        }
        What::Song => (Mode::Song, project.song_bars()),
    };

    let step = Sequencer::frames_per_step(sr, project.bpm);
    let body = (step * STEPS as f64 * bars as f64).ceil() as usize;
    let tail = (sr * TAIL_SECONDS) as usize;

    let mut out = vec![0.0f32; (body + tail) * 2];
    sequencer.play(mode);
    sequencer.render(&mut out[..body * 2]);
    sequencer.stop();
    sequencer.render(&mut out[body * 2..]);
    // Long echoes and reverbs (a plugin's, mostly) can still be ringing. Keep
    // going a second at a time until it has died away, within reason.
    let second = EXPORT_SAMPLE_RATE as usize * 2;
    let mut extra = 0;
    while extra < LONGEST_EXTRA_TAIL && out[out.len() - second / 4..].iter().any(|s| s.abs() > 1.0e-3) {
        let from = out.len();
        out.resize(from + second, 0.0);
        sequencer.render(&mut out[from..]);
        extra += 1;
    }
    out
}

/// How one track came out in a [`MixReport`].
#[derive(Debug, serde::Serialize)]
pub struct TrackLevel {
    pub id: u32,
    pub name: String,
    /// Average level in dB below full scale; `None` if the track made no sound at all.
    pub level_db: Option<f32>,
}

/// What a render sounds like, in numbers, for someone who cannot listen to it.
#[derive(Debug, serde::Serialize)]
pub struct MixReport {
    pub seconds: f32,
    /// Average and loudest level in dB below full scale (0 is the maximum).
    pub level_db: f32,
    pub peak_db: f32,
    /// How much of the time the mix is pressed against its ceiling, in percent.
    pub near_max_percent: f32,
    /// 0 is mono (left and right identical); bigger is wider.
    pub stereo_width: f32,
    /// Share of the sound below 200 Hz, between, and above 4 kHz, in percent.
    pub low_percent: f32,
    pub mid_percent: f32,
    pub high_percent: f32,
    /// Average level of each stretch of four bars, in dB, in order.
    pub four_bar_levels_db: Vec<f32>,
    /// Each track on its own (after its effects, before the shared echo and reverb), loudest first.
    pub tracks: Vec<TrackLevel>,
    /// Plain-language observations worth acting on.
    pub warnings: Vec<String>,
}

fn decibels(mean_square: f64) -> f32 {
    (10.0 * mean_square.max(1.0e-12).log10()) as f32
}

/// Renders the music and measures it.
pub fn check(project: &Project, what: What) -> MixReport {
    let sr = EXPORT_SAMPLE_RATE as f64;
    let mut offline = crate::plugins::Offline::new(project, sr as f32);
    let mut warnings = offline.problems.clone();
    let bank = Arc::new(SoundBank::new(sr as f32));
    let mut sequencer = Sequencer::new(bank, sr as f32, Box::new(Snapshot::from(project)));
    for (id, instrument) in offline.instruments.drain(..) {
        sequencer.set_external(id, Some(instrument));
    }
    for (id, effect) in offline.effects.drain(..) {
        sequencer.set_effect(id, Some(effect));
    }
    let (mode, bars) = match what {
        What::Pattern { pattern, loops } => {
            (Mode::Loop(pattern), loops as usize * project.pattern_bars[pattern.min(PATTERNS - 1)] as usize)
        }
        What::Song => (Mode::Song, project.song_bars()),
    };
    let step = Sequencer::frames_per_step(sr, project.bpm);
    let bar = step * STEPS as f64;
    let frames = (bar * bars as f64).ceil() as usize;
    let mut audio = vec![0.0f32; frames * 2];
    sequencer.play(mode);
    sequencer.render(&mut audio);
    let (levels, _) = sequencer.take_levels();

    // Overall numbers, and a rough split into low, middle and high with two gentle filters.
    let (mut sum, mut peak, mut hot, mut side) = (0.0f64, 0.0f32, 0usize, 0.0f64);
    let (mut low_state, mut high_state) = (0.0f32, 0.0f32);
    let (mut low, mut mid, mut high) = (0.0f64, 0.0f64, 0.0f64);
    let low_k = 1.0 - (-std::f32::consts::TAU * 200.0 / sr as f32).exp();
    let high_k = 1.0 - (-std::f32::consts::TAU * 4000.0 / sr as f32).exp();
    for frame in audio.chunks_exact(2) {
        let (l, r) = (frame[0], frame[1]);
        sum += (l * l + r * r) as f64;
        peak = peak.max(l.abs()).max(r.abs());
        hot += (l.abs() > 0.95) as usize + (r.abs() > 0.95) as usize;
        side += ((l - r) * (l - r)) as f64;
        let centre = (l + r) * 0.5;
        low_state += low_k * (centre - low_state);
        high_state += high_k * (centre - high_state);
        low += (low_state * low_state) as f64;
        high += ((centre - high_state) * (centre - high_state)) as f64;
        mid += ((high_state - low_state) * (high_state - low_state)) as f64;
    }
    let samples = (frames * 2).max(1) as f64;
    let bands = (low + mid + high).max(1.0e-12);
    let four_bars = ((bar * 4.0) as usize * 2).max(2);
    let four_bar_levels_db: Vec<f32> = audio
        .chunks(four_bars)
        .map(|part| decibels(part.iter().map(|s| (s * s) as f64).sum::<f64>() / part.len() as f64).round())
        .collect();

    let mut tracks: Vec<TrackLevel> = project
        .tracks
        .iter()
        .zip(levels)
        .map(|(t, level)| TrackLevel {
            id: t.id,
            name: t.name.clone(),
            level_db: (level > 0.0).then(|| (decibels(level) * 10.0).round() / 10.0),
        })
        .collect();
    tracks.sort_by(|a, b| b.level_db.unwrap_or(f32::MIN).total_cmp(&a.level_db.unwrap_or(f32::MIN)));

    let report_level = decibels(sum / samples);
    let near_max = 100.0 * hot as f32 / samples as f32;
    let loudest = tracks.first().and_then(|t| t.level_db);
    if frames == 0 {
        warnings.push("There is nothing to play: the song grid is empty.".into());
    }
    if near_max > 1.0 {
        warnings.push(format!("The mix is pressed against its ceiling {near_max:.1}% of the time and will sound crushed; turn the loudest tracks down."));
    }
    if frames > 0 && report_level < -24.0 {
        warnings.push("The whole mix is very quiet.".into());
    }
    for track in &tracks {
        match (track.level_db, loudest) {
            (None, _) => warnings.push(format!("\"{}\" makes no sound here (empty, muted, not in the song, or its plugin is missing).", track.name)),
            (Some(level), Some(top)) if level < top - 30.0 => {
                warnings.push(format!("\"{}\" is {:.0} dB below the loudest track and will be hard to hear.", track.name, top - level))
            }
            _ => {}
        }
    }
    if frames > 0 && low / bands > 0.8 {
        warnings.push("Almost all the sound is below 200 Hz: bass-heavy, with little else to hear on small speakers.".into());
    }
    if frames > 0 && high / bands < 0.002 {
        warnings.push("There is almost nothing above 4 kHz, so it will sound dull; add hats, cymbals or more Brightness.".into());
    }
    let round = |x: f32| (x * 10.0).round() / 10.0;
    MixReport {
        seconds: round(frames as f32 / sr as f32),
        level_db: round(report_level),
        peak_db: round(decibels((peak * peak) as f64)),
        near_max_percent: (near_max * 100.0).round() / 100.0,
        stereo_width: ((side / samples * 2.0).sqrt() as f32 * 1000.0).round() / 1000.0,
        low_percent: round(100.0 * (low / bands) as f32),
        mid_percent: round(100.0 * (mid / bands) as f32),
        high_percent: round(100.0 * (high / bands) as f32),
        four_bar_levels_db,
        tracks,
        warnings,
    }
}

/// The loudness most streaming services play music at, in LUFS.
pub const TARGET_LOUDNESS: f32 = -14.0;
/// Normalised files peak no higher than this (1 dB below the maximum).
const PEAK_CEILING: f32 = 0.891;

/// How loud interleaved stereo audio sounds to a listener, in LUFS: the
/// standard broadcast measure (ITU-R BS.1770), which weighs frequencies the
/// way the ear does and ignores silent stretches. Returns `None` for silence.
pub fn loudness(samples: &[f32], sample_rate: f32) -> Option<f32> {
    // Two filters model the ear: a treble lift, then a cut of the very lowest bass.
    let biquad = |b: [f64; 3], a: [f64; 3], input: &[f64]| -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        input
            .iter()
            .map(|&x| {
                let y = (b[0] * x + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2) / a[0];
                (x2, x1, y2, y1) = (x1, x, y1, y);
                y
            })
            .collect()
    };
    let tau = std::f64::consts::TAU;
    let fs = sample_rate as f64;
    let shelf = {
        let (gain, q, w) = (10f64.powf(4.0 / 40.0), std::f64::consts::FRAC_1_SQRT_2, tau * 1500.0 / fs);
        let (alpha, cos, root) = (w.sin() / (2.0 * q), w.cos(), 2.0 * gain.sqrt() * (w.sin() / (2.0 * q)));
        let _ = alpha;
        (
            [gain * ((gain + 1.0) + (gain - 1.0) * cos + root), -2.0 * gain * ((gain - 1.0) + (gain + 1.0) * cos), gain * ((gain + 1.0) + (gain - 1.0) * cos - root)],
            [(gain + 1.0) - (gain - 1.0) * cos + root, 2.0 * ((gain - 1.0) - (gain + 1.0) * cos), (gain + 1.0) - (gain - 1.0) * cos - root],
        )
    };
    let highpass = {
        let w = tau * 38.0 / fs;
        let (alpha, cos) = (w.sin() / (2.0 * 0.5), w.cos());
        ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    };
    let weighted: Vec<Vec<f64>> = (0..2)
        .map(|side| {
            let channel: Vec<f64> = samples.iter().skip(side).step_by(2).map(|s| *s as f64).collect();
            biquad(highpass.0, highpass.1, &biquad(shelf.0, shelf.1, &channel))
        })
        .collect();

    // Measured in overlapping 0.4 s windows, so quiet passages and gaps can be left out.
    let window = (0.4 * fs) as usize;
    let hop = window / 4;
    let frames = weighted[0].len();
    if frames < window {
        return None;
    }
    let energy: Vec<f64> = (0..=(frames - window) / hop)
        .map(|n| {
            let range = n * hop..n * hop + window;
            weighted.iter().map(|c| c[range.clone()].iter().map(|x| x * x).sum::<f64>() / window as f64).sum()
        })
        .collect();
    let lufs = |z: f64| -0.691 + 10.0 * z.max(1.0e-12).log10();
    let mean = |xs: &[f64]| xs.iter().sum::<f64>() / xs.len().max(1) as f64;
    let audible: Vec<f64> = energy.iter().copied().filter(|z| lufs(*z) > -70.0).collect();
    if audible.is_empty() {
        return None;
    }
    let floor = lufs(mean(&audible)) - 10.0;
    let counted: Vec<f64> = audible.iter().copied().filter(|z| lufs(*z) > floor).collect();
    Some(lufs(mean(&counted)) as f32)
}

/// Turns the audio up or down so it is as loud as other music
/// ([`TARGET_LOUDNESS`]), without letting its peaks go over the ceiling.
/// Returns the change made, in dB.
pub fn normalise(samples: &mut [f32], sample_rate: f32) -> f32 {
    let Some(now) = loudness(samples, sample_rate) else { return 0.0 };
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1.0e-9);
    let wanted = 10f32.powf((TARGET_LOUDNESS - now) / 20.0);
    let gain = wanted.min(PEAK_CEILING / peak);
    for sample in samples.iter_mut() {
        *sample *= gain;
    }
    20.0 * gain.log10()
}

fn check_request(project: &Project, what: What) -> Result<(), String> {
    match what {
        What::Pattern { pattern, loops } => {
            if pattern >= PATTERNS {
                return Err(format!("Pattern {pattern} does not exist"));
            }
            if !(1..=64).contains(&loops) {
                return Err("Choose between 1 and 64 repeats".into());
            }
        }
        What::Song => {
            if project.song_bars() == 0 {
                return Err("The song is empty. Paint some blocks in the Song view first.".into());
            }
        }
    }
    Ok(())
}

/// The kinds of sound file the app can write, chosen by the file's ending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Wav,
    Mp3,
    Flac,
}

impl Format {
    pub const ENDINGS: [&'static str; 3] = ["wav", "mp3", "flac"];

    pub fn of(path: &Path) -> Result<Format, String> {
        match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
            Some("wav") => Ok(Format::Wav),
            Some("mp3") => Ok(Format::Mp3),
            Some("flac") => Ok(Format::Flac),
            _ => Err("The file name must end in .wav, .mp3 or .flac".into()),
        }
    }
}

fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16
}

/// Writes interleaved stereo audio to `path` in the format its ending asks for.
pub fn write_audio(samples: &[f32], path: &Path) -> Result<(), String> {
    let cannot = |e: String| format!("Could not write the file: {e}");
    match Format::of(path)? {
        Format::Wav => {
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: EXPORT_SAMPLE_RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::create(path, spec).map_err(|e| cannot(e.to_string()))?;
            for sample in samples {
                writer.write_sample(to_i16(*sample)).map_err(|e| cannot(e.to_string()))?;
            }
            writer.finalize().map_err(|e| cannot(e.to_string()))
        }
        Format::Mp3 => {
            use mp3lame_encoder::{Bitrate, Builder, DualPcm, FlushNoGap, Quality};
            let lame = |what: &str| format!("The MP3 encoder would not {what}");
            let mut builder = Builder::new().ok_or_else(|| lame("start"))?;
            builder.set_num_channels(2).map_err(|_| lame("take stereo"))?;
            builder.set_sample_rate(EXPORT_SAMPLE_RATE).map_err(|_| lame("take the sample rate"))?;
            builder.set_brate(Bitrate::Kbps192).map_err(|_| lame("take the bitrate"))?;
            builder.set_quality(Quality::Best).map_err(|_| lame("take the quality"))?;
            let mut encoder = builder.build().map_err(|_| lame("start"))?;
            let left: Vec<i16> = samples.iter().step_by(2).map(|s| to_i16(*s)).collect();
            let right: Vec<i16> = samples.iter().skip(1).step_by(2).map(|s| to_i16(*s)).collect();
            let mut out: Vec<u8> = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(left.len()) + 8192);
            let written = encoder
                .encode(DualPcm { left: &left, right: &right }, out.spare_capacity_mut())
                .map_err(|_| lame("encode"))?;
            // SAFETY: the encoder reports how many bytes of the spare capacity it filled.
            unsafe { out.set_len(out.len() + written) };
            let written = encoder.flush::<FlushNoGap>(out.spare_capacity_mut()).map_err(|_| lame("finish"))?;
            // SAFETY: as above.
            unsafe { out.set_len(out.len() + written) };
            std::fs::write(path, out).map_err(|e| cannot(e.to_string()))
        }
        Format::Flac => {
            use flacenc::component::BitRepr;
            use flacenc::error::Verify;
            let ints: Vec<i32> = samples.iter().map(|s| to_i16(*s) as i32).collect();
            let config = flacenc::config::Encoder::default().into_verified().map_err(|_| cannot("bad FLAC settings".into()))?;
            let source = flacenc::source::MemSource::from_samples(&ints, 2, 16, EXPORT_SAMPLE_RATE as usize);
            let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
                .map_err(|_| cannot("the FLAC encoder failed".into()))?;
            let mut sink = flacenc::bitsink::ByteSink::new();
            stream.write(&mut sink).map_err(|_| cannot("the FLAC encoder failed".into()))?;
            std::fs::write(path, sink.as_slice()).map_err(|e| cannot(e.to_string()))
        }
    }
}

/// Renders the music to a sound file (WAV, MP3 or FLAC, by the file's
/// ending). With `normalise`, it is made as loud as other music first.
pub fn export_file(project: &Project, path: &Path, what: What, normalise_it: bool) -> Result<(), String> {
    check_request(project, what)?;
    Format::of(path)?;
    let mut samples = render(project, what);
    if normalise_it {
        normalise(&mut samples, EXPORT_SAMPLE_RATE as f32);
    }
    write_audio(&samples, path)
}

/// Renders every track that makes sound to a file of its own in `folder`
/// (with its share of the echo and reverb), so the song can be mixed
/// elsewhere. Returns the files written.
pub fn export_stems(project: &Project, folder: &Path, what: What, format: Format) -> Result<Vec<std::path::PathBuf>, String> {
    check_request(project, what)?;
    std::fs::create_dir_all(folder).map_err(|e| format!("Could not make the folder: {e}"))?;
    let ending = Format::ENDINGS[format as usize];
    let mut written = Vec::new();
    for (index, track) in project.tracks.iter().enumerate() {
        if track.muted {
            continue;
        }
        let mut alone = project.clone();
        for other in &mut alone.tracks {
            other.solo = false;
            other.muted = other.id != track.id;
        }
        let samples = render(&alone, what);
        if samples.iter().all(|s| *s == 0.0) {
            continue; // nothing on this track here
        }
        let safe: String = track.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        let path = folder.join(format!("{:02} {}.{ending}", index + 1, safe.trim()));
        write_audio(&samples, &path)?;
        written.push(path);
    }
    if written.is_empty() {
        return Err("No track makes any sound, so there was nothing to write".into());
    }
    Ok(written)
}

/// Kept for callers that only ever want a plain WAV.
#[cfg(test)]
pub fn export_wav(project: &Project, path: &Path, what: What) -> Result<(), String> {
    export_file(project, path, what, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_has_the_expected_length_and_content() {
        let project = Project::starter(); // 120 BPM: one loop is exactly 2 seconds
        let path = std::env::temp_dir().join(format!("stepple-test-{}.wav", std::process::id()));
        export_wav(&project, &path, What::Pattern { pattern: 0, loops: 2 }).unwrap();

        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (2, 44_100, 16));
        // 2 loops x 2 s + 3 s tail = 7 s
        assert_eq!(reader.duration(), 7 * 44_100);

        let samples: Vec<i16> = reader.samples::<i16>().map(|s| s.unwrap()).collect();
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 5_000, "export is too quiet: peak {peak}");
        // The last quarter second of the tail has faded to silence.
        let end = &samples[samples.len() - 2 * 11_025..];
        assert!(end.iter().all(|s| s.unsigned_abs() < 40));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn song_export_covers_the_whole_arrangement() {
        // The starter song is 8 bars: drums only for 2 bars, melody from bar 4.
        let samples = render(&Project::starter(), What::Song);
        let bar = 2 * 88_200; // interleaved stereo samples per bar at 120 BPM
        assert_eq!(samples.len(), 8 * bar + 2 * 3 * 44_100, "8 bars plus the 3 s tail");
        let energy = |range: std::ops::Range<usize>| samples[range].iter().map(|s| s * s).sum::<f32>();
        assert!(energy(0..bar) > 1.0);
        assert!(energy(4 * bar..5 * bar) > energy(0..bar) * 1.2, "later bars have more layers");
    }

    #[test]
    fn a_mix_report_describes_what_a_listener_would_hear() {
        let mut project = Project::starter();
        let report = check(&project, What::Song);
        assert_eq!(report.seconds, 16.0, "8 bars at 120 BPM");
        assert!(report.level_db < -3.0 && report.level_db > -25.0, "{}", report.level_db);
        assert!(report.peak_db <= 0.0 && report.peak_db > report.level_db);
        assert_eq!(report.stereo_width, 0.0, "the built-in sounds are centred");
        assert!((report.low_percent + report.mid_percent + report.high_percent - 100.0).abs() < 0.5);
        assert_eq!(report.four_bar_levels_db.len(), 2);
        assert!(report.four_bar_levels_db[1] > report.four_bar_levels_db[0], "the second half has more layers");
        assert_eq!(report.tracks.len(), 5);
        assert_eq!(report.tracks[0].name, "Kick", "the kick is the loudest track");
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);

        // Problems are pointed out in words: a silent track, a buried one, and a pan that shows as width.
        let (hat, synth) = (project.tracks[2].id, project.tracks[4].id);
        project.apply(crate::project::Command::SetMuted { track: synth, muted: true }).unwrap();
        project.apply(crate::project::Command::SetVolume { track: hat, volume: 0.01 }).unwrap();
        project.apply(crate::project::Command::SetPan { track: project.tracks[1].id, pan: 1.0 }).unwrap();
        let report = check(&project, What::Song);
        assert!(report.warnings.iter().any(|w| w.contains("Synth") && w.contains("no sound")), "{:?}", report.warnings);
        assert!(report.warnings.iter().any(|w| w.contains("Hi-hat") && w.contains("hard to hear")), "{:?}", report.warnings);
        assert!(report.stereo_width > 0.0);
        assert_eq!(report.tracks.last().unwrap().level_db, None);

        project.apply(crate::project::Command::ClearSong).unwrap();
        assert!(check(&project, What::Song).warnings[0].contains("nothing to play"));
        // One pattern on repeat can be checked too.
        assert_eq!(check(&project, What::Pattern { pattern: 0, loops: 2 }).seconds, 4.0);
    }

    #[test]
    fn loudness_is_measured_the_standard_way_and_can_be_matched() {
        // A full-scale 1 kHz sine in both channels reads about -3 LUFS by definition
        // (the standard's reference: 0 dBFS at 997 Hz in one channel is -3.01).
        let sr = 44_100.0;
        let tone = |amplitude: f32| -> Vec<f32> {
            (0..44_100 * 3).flat_map(|i| { let s = amplitude * (i as f32 * 997.0 * std::f32::consts::TAU / sr).sin(); [s, s] }).collect()
        };
        let full = loudness(&tone(1.0), sr).unwrap();
        assert!((full - 0.0).abs() < 0.3, "two full-scale channels: {full}");
        let quiet = loudness(&tone(0.1), sr).unwrap();
        assert!((full - quiet - 20.0).abs() < 0.1, "ten times quieter is 20 units lower");
        assert_eq!(loudness(&vec![0.0; 88_200], sr), None);
        assert_eq!(loudness(&[0.5; 100], sr), None, "too short to measure");

        // Matching: a quiet tone is brought up to the target; silence is left alone.
        let mut audio = tone(0.05);
        let change = normalise(&mut audio, sr);
        assert!(change > 5.0);
        assert!((loudness(&audio, sr).unwrap() - TARGET_LOUDNESS).abs() < 0.2);
        // A drum hit with lots of silence cannot reach the target without clipping: peaks win.
        let mut hit = vec![0.0f32; 88_200 * 2];
        hit[..200].fill(0.5);
        normalise(&mut hit, sr);
        assert!((hit.iter().fold(0.0f32, |m, s| m.max(s.abs())) - PEAK_CEILING).abs() < 0.001);
        assert_eq!(normalise(&mut vec![0.0; 88_200], sr), 0.0);
    }

    #[test]
    fn every_format_and_separate_tracks_can_be_written() {
        let project = Project::starter();
        let dir = std::env::temp_dir().join(format!("stepple-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let what = What::Pattern { pattern: 0, loops: 1 };
        let mut sizes = Vec::new();
        for ending in Format::ENDINGS {
            let path = dir.join(format!("beat.{ending}"));
            export_file(&project, &path, what, true).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let magic: &[u8] = match ending { "wav" => b"RIFF", "flac" => b"fLaC", _ => &[0xFF] };
            assert!(bytes.starts_with(magic) || (ending == "mp3" && bytes[0] == 0xFF), "{ending} does not look like {ending}");
            sizes.push(bytes.len());
        }
        assert!(sizes[1] < sizes[0] / 4, "the MP3 is much smaller than the WAV: {sizes:?}");
        assert!(sizes[2] < sizes[0], "the FLAC is smaller than the WAV: {sizes:?}");
        // The normalised WAV reads at the target loudness (or is held back only by its peaks).
        let mut reader = hound::WavReader::open(dir.join("beat.wav")).unwrap();
        let samples: Vec<f32> = reader.samples::<i16>().map(|s| s.unwrap() as f32 / i16::MAX as f32).collect();
        let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let measured = loudness(&samples, 44_100.0).unwrap();
        assert!((measured - TARGET_LOUDNESS).abs() < 0.5 || (peak - PEAK_CEILING).abs() < 0.01, "{measured} LUFS, peak {peak}");

        // One file per track that plays in pattern A (all five), named after the track.
        let stems = export_stems(&project, &dir.join("tracks"), what, Format::Wav).unwrap();
        let names: Vec<String> = stems.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["01 Kick.wav", "02 Clap.wav", "03 Hi-hat.wav", "04 Bass.wav", "05 Synth.wav"]);
        // Muted tracks and tracks with nothing to play are left out.
        let mut fewer = project.clone();
        fewer.apply(crate::project::Command::SetMuted { track: fewer.tracks[0].id, muted: true }).unwrap();
        fewer.apply(crate::project::Command::AddTrack { sound: crate::project::Sound::Crash }).unwrap();
        assert_eq!(export_stems(&fewer, &dir.join("fewer"), what, Format::Flac).unwrap().len(), 4);
        assert!(export_file(&project, &dir.join("beat.ogg"), what, false).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bad_requests_are_rejected() {
        let path = std::env::temp_dir().join("stepple-never-written.wav");
        let mut project = Project::starter();
        assert!(export_wav(&project, &path, What::Pattern { pattern: 0, loops: 0 }).is_err());
        assert!(export_wav(&project, &path, What::Pattern { pattern: PATTERNS, loops: 1 }).is_err());
        project.apply(crate::project::Command::ClearSong).unwrap();
        assert!(export_wav(&project, &path, What::Song).is_err());
        assert!(!path.exists());
    }
}
