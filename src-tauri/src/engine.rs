//! Live audio output. Owns the sound card stream and forwards messages to
//! the [`Sequencer`] running on the audio thread through a lock-free queue.

use crate::project::DEFAULT_VELOCITY;
use crate::sequencer::{External, ExternalEffect, Mode, Sequencer, Snapshot};
use crate::sounds::SoundBank;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};

const CHUNK_FRAMES: usize = 1024;

enum Msg {
    Snapshot(Box<Snapshot>),
    /// Connects (or with `None` removes) the outside instrument for a track id.
    External(u32, Option<Box<dyn External>>),
    /// Connects (or removes) the outside effect a track's sound passes through.
    Effect(u32, Option<Box<dyn ExternalEffect>>),
    /// Mode, the song bar to start at, and bars to keep repeating (from, up to).
    Play(Mode, usize, Option<(usize, usize)>),
    SetLoop(usize),
    Stop,
    Trigger { sound: usize, gain: f32 },
    Note { track: usize, pitch: u8 },
    /// A key going down (`velocity` above 0) or coming up on a keyboard.
    Live { track: usize, pitch: u8, velocity: f32 },
    /// Switches the metronome's tick on each beat on or off.
    Click(bool),
}

/// Things the audio thread has finished with, handed back so their memory
/// is freed (and plugins are released) away from it.
enum Used {
    Snapshot(#[allow(dead_code)] Box<Snapshot>),
    External(#[allow(dead_code)] Box<dyn External>),
    Effect(#[allow(dead_code)] Box<dyn ExternalEffect>),
}

pub struct Engine {
    tx: Mutex<rtrb::Producer<Msg>>,
    /// Old snapshots handed back by the audio thread, to be freed here.
    used: Mutex<rtrb::Consumer<Used>>,
    playhead: Arc<AtomicI32>,
    /// How far through the sounding step playback is, in thousandths.
    progress: Arc<AtomicU32>,
    /// How loud each track slot was in the latest stretch of sound (mean square, as `f32` bits).
    levels: Arc<[AtomicU32; crate::project::MAX_TRACKS]>,
    /// The loudest moment of the whole mix lately (0 to 1, as `f32` bits); it sinks back slowly.
    peak: Arc<AtomicU32>,
    sample_rate: f32,
}

impl Engine {
    /// Opens the default output device and starts the stream.
    pub fn start(snapshot: Box<Snapshot>) -> Result<Engine, String> {
        let (tx, rx) = rtrb::RingBuffer::<Msg>::new(64);
        let (used_tx, used_rx) = rtrb::RingBuffer::<Used>::new(64);
        let playhead = Arc::new(AtomicI32::new(-1));
        let progress = Arc::new(AtomicU32::new(0));
        let thread_progress = progress.clone();
        let levels: Arc<[AtomicU32; crate::project::MAX_TRACKS]> = Arc::new(std::array::from_fn(|_| AtomicU32::new(0)));
        let thread_levels = levels.clone();
        let peak = Arc::new(AtomicU32::new(0));
        let thread_peak = peak.clone();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<f32, String>>();

        // The stream is not `Send` on every platform, so it lives on its own
        // thread for the lifetime of the app.
        let thread_playhead = playhead.clone();
        std::thread::Builder::new()
            .name("audio-stream".into())
            .spawn(move || match open_stream(snapshot, rx, used_tx, thread_playhead, thread_progress, thread_levels, thread_peak) {
                Ok((stream, sample_rate)) => {
                    let _ = ready_tx.send(Ok(sample_rate));
                    let _keep_alive = stream;
                    loop {
                        std::thread::park();
                    }
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            })
            .map_err(|e| e.to_string())?;

        let sample_rate = ready_rx
            .recv()
            .map_err(|_| "The audio thread stopped unexpectedly".to_string())??;
        Ok(Engine { tx: Mutex::new(tx), used: Mutex::new(used_rx), playhead, progress, levels, peak, sample_rate })
    }

    fn send(&self, msg: Msg) {
        // A full queue means the audio thread is stalled; dropping the
        // message is better than blocking the UI.
        let _ = self.tx.lock().unwrap().push(msg);
        self.collect();
    }

    /// Frees whatever the audio thread has finished with.
    pub fn collect(&self) {
        let mut used = self.used.lock().unwrap();
        while used.pop().is_ok() {}
    }

    /// The sound card's sample rate, which plugins must be set up for.
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Connects an outside instrument to the track with this id, or removes it.
    pub fn set_external(&self, id: u32, instrument: Option<Box<dyn External>>) {
        self.send(Msg::External(id, instrument));
    }

    /// Connects an outside effect to the track with this id, or removes it.
    pub fn set_effect(&self, id: u32, effect: Option<Box<dyn ExternalEffect>>) {
        self.send(Msg::Effect(id, effect));
    }

    pub fn set_snapshot(&self, snapshot: Box<Snapshot>) {
        self.send(Msg::Snapshot(snapshot));
    }

    /// Starts playing. In song mode, `bar` is where to start and `repeat`
    /// (from, up to but not including) keeps going round those bars.
    pub fn play(&self, mode: Mode, bar: usize, repeat: Option<(usize, usize)>) {
        self.send(Msg::Play(mode, bar, repeat));
    }

    /// Where playback is: the step and the song bar (-1 when not in the
    /// song), or `None` when stopped.
    pub fn position(&self) -> Option<(i32, i32)> {
        let packed = self.playhead.load(Ordering::Relaxed);
        (packed >= 0).then(|| (packed & 0xff, (packed >> 8) - 1))
    }

    /// How far through the sounding step playback is, from 0 to 1.
    pub fn step_progress(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// How loud each track slot is right now, in decibels (0 is full level; silence is -120).
    pub fn levels_db(&self) -> Vec<f32> {
        self.levels
            .iter()
            .map(|level| (10.0 * f32::from_bits(level.load(Ordering::Relaxed)).max(1e-12).log10()).max(-120.0))
            .collect()
    }

    /// The loudest recent moment of the whole mix, in decibels (0 is the ceiling).
    pub fn peak_db(&self) -> f32 {
        (20.0 * f32::from_bits(self.peak.load(Ordering::Relaxed)).max(1e-6).log10()).max(-120.0)
    }

    /// Switches the metronome on or off: a tick on every beat while playing.
    pub fn set_click(&self, on: bool) {
        self.send(Msg::Click(on));
    }

    /// Switches the repeating pattern without restarting playback.
    pub fn set_loop(&self, pattern: usize) {
        self.send(Msg::SetLoop(pattern));
    }

    pub fn stop(&self) {
        self.send(Msg::Stop);
    }

    pub fn trigger(&self, sound: usize, gain: f32) {
        self.send(Msg::Trigger { sound, gain });
    }

    /// Plays a short synth note on the track in slot `track`.
    pub fn note(&self, track: usize, pitch: u8) {
        self.send(Msg::Note { track, pitch });
    }

    /// A key held down on a keyboard: the track sounds until [`Engine::live_off`].
    pub fn live_on(&self, track: usize, pitch: u8, velocity: f32) {
        self.send(Msg::Live { track, pitch, velocity: velocity.max(0.01) });
    }

    pub fn live_off(&self, track: usize, pitch: u8) {
        self.send(Msg::Live { track, pitch, velocity: 0.0 });
    }

    /// Shared playback position: -1 when stopped, otherwise the step in the
    /// low 8 bits and (song bar + 1) above them, with 0 meaning "not in song mode".
    pub fn playhead(&self) -> Arc<AtomicI32> {
        self.playhead.clone()
    }
}

fn open_stream(
    snapshot: Box<Snapshot>,
    rx: rtrb::Consumer<Msg>,
    used: rtrb::Producer<Used>,
    playhead: Arc<AtomicI32>,
    progress: Arc<AtomicU32>,
    levels: Arc<[AtomicU32; crate::project::MAX_TRACKS]>,
    peak: Arc<AtomicU32>,
) -> Result<(cpal::Stream, f32), String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("No speakers or headphones were found")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();

    let sample_rate = config.sample_rate as f32;
    let bank = Arc::new(SoundBank::new(sample_rate));
    let sequencer = Sequencer::new(bank, sample_rate, snapshot);

    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, sequencer, rx, used, playhead, progress.clone(), levels.clone(), peak.clone()),
        SampleFormat::I16 => build::<i16>(&device, config, sequencer, rx, used, playhead, progress.clone(), levels.clone(), peak.clone()),
        SampleFormat::U16 => build::<u16>(&device, config, sequencer, rx, used, playhead, progress.clone(), levels.clone(), peak.clone()),
        SampleFormat::I32 => build::<i32>(&device, config, sequencer, rx, used, playhead, progress.clone(), levels.clone(), peak.clone()),
        other => Err(format!("The sound card uses an unsupported format ({other})")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, sample_rate))
}

fn build<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut sequencer: Sequencer,
    mut rx: rtrb::Consumer<Msg>,
    mut used: rtrb::Producer<Used>,
    playhead: Arc<AtomicI32>,
    progress: Arc<AtomicU32>,
    levels: Arc<[AtomicU32; crate::project::MAX_TRACKS]>,
    peak: Arc<AtomicU32>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let mut scratch = vec![0.0f32; CHUNK_FRAMES * 2];

    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                while let Ok(msg) = rx.pop() {
                    match msg {
                        Msg::Snapshot(s) => {
                            // Hand the old one back so it is freed off this thread.
                            let _ = used.push(Used::Snapshot(sequencer.set_snapshot(s)));
                        }
                        Msg::External(id, instrument) => {
                            if let Some(old) = sequencer.set_external(id, instrument) {
                                let _ = used.push(Used::External(old));
                            }
                        }
                        Msg::Effect(id, effect) => {
                            if let Some(old) = sequencer.set_effect(id, effect) {
                                let _ = used.push(Used::Effect(old));
                            }
                        }
                        Msg::Play(mode, bar, repeat) => sequencer.play_from(mode, bar, repeat),
                        Msg::SetLoop(pattern) => sequencer.set_loop(pattern),
                        Msg::Stop => sequencer.stop(),
                        Msg::Trigger { sound, gain } => sequencer.trigger(sound, gain),
                        Msg::Note { track, pitch } => sequencer.note_on(track, pitch, 0.25, DEFAULT_VELOCITY),
                        Msg::Live { track, pitch, velocity } if velocity > 0.0 => sequencer.live_on(track, pitch, velocity),
                        Msg::Live { track, pitch, .. } => sequencer.live_off(track, pitch),
                        Msg::Click(on) => sequencer.set_click(on),
                    }
                }
                let mut loudest = f32::from_bits(peak.load(Ordering::Relaxed)) * 0.9;
                for chunk in data.chunks_mut(CHUNK_FRAMES * channels) {
                    let frames = chunk.len() / channels;
                    let stereo = &mut scratch[..frames * 2];
                    sequencer.render(stereo);
                    loudest = stereo.iter().fold(loudest, |m, s| m.max(s.abs()));
                    for (out, lr) in chunk.chunks_mut(channels).zip(stereo.chunks_exact(2)) {
                        if channels == 1 {
                            out[0] = T::from_sample((lr[0] + lr[1]) * 0.5);
                        } else {
                            out[0] = T::from_sample(lr[0]);
                            out[1] = T::from_sample(lr[1]);
                            for extra in &mut out[2..] {
                                *extra = T::EQUILIBRIUM;
                            }
                        }
                    }
                }
                peak.store(loudest.to_bits(), Ordering::Relaxed);
                let step = sequencer.playhead();
                let packed = if step < 0 { -1 } else { ((sequencer.playhead_bar() + 1) << 8) | step };
                playhead.store(packed, Ordering::Relaxed);
                progress.store((sequencer.step_progress() * 1000.0) as u32, Ordering::Relaxed);
                // Level meters: a smoothed reading, so short gaps do not make it jump about.
                let (now, _) = sequencer.take_levels();
                for (shown, now) in levels.iter().zip(now) {
                    let before = f32::from_bits(shown.load(Ordering::Relaxed));
                    shown.store((before * 0.8 + now as f32 * 0.2).to_bits(), Ordering::Relaxed);
                }
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .map_err(|e| e.to_string())
}
