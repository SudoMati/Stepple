//! The step sequencer, synth, effects and mixer. Pure DSP: no allocation, locking or
//! I/O in [`Sequencer::render`], so the same code runs on the live audio
//! thread and in offline export.

use crate::effects::{Echo, Reverb, Shape, Shaper};
use crate::project::{
    step, DEFAULT_VELOCITY, Fx, Project, Source, Sweep, SweepTarget, SynthParams, Wave, Wobble, WobbleShape,
    WobbleTarget, MAX_NOTES, MAX_PATTERN_BARS, MAX_SWEEPS, MAX_TRACKS, PATTERNS, SONG_BARS, STEPS,
};
use crate::sounds::SoundBank;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

const DRUM_VOICES: usize = 32;
const SYNTH_VOICES: usize = 32;
/// Envelope level (about -66 dB) below which a fading note is switched off.
const SILENCE: f32 = 0.0005;
/// Mixer channel for sounds that belong to no track (previews): no effects.
const DRY: usize = MAX_TRACKS;
/// The echo repeats every three steps (a "dotted eighth"), the classic
/// rhythm that fills the gaps between notes instead of landing on them.
/// Longest echo gap: three steps at the slowest tempo (40 BPM), with headroom.
const MAX_ECHO_SECONDS: f32 = 3.2; // eight steps at 40 BPM is three seconds
/// Each voice's filter is re-tuned once per this many frames (under half a millisecond).
const CONTROL_FRAMES: u32 = 16;
/// How long a pumped track takes to swell back after a kick, in seconds.
const PUMP_SECONDS: f32 = 0.16;
/// The mix is made in blocks of this many frames. It is shorter than the
/// shortest possible step, so at most one step starts inside a block.
pub const BLOCK: usize = 256;
/// Most notes that outside instruments can be holding at once.
const EXTERNAL_NOTES: usize = 64;
const NO_EXTERNAL: usize = usize::MAX;

/// An instrument that lives outside the built-in synth, such as a plugin.
/// The sequencer feeds it notes and mixes what it plays into the track.
/// Everything here is called on the audio thread.
pub trait External: Send {
    /// A note starts `offset` frames into the next block. `velocity` is 0 to 1.
    fn note_on(&mut self, pitch: u8, velocity: f32, offset: usize);
    /// A note ends `offset` frames into the next block.
    fn note_off(&mut self, pitch: u8, offset: usize);
    /// Fills `left` and `right` (same length, at most [`BLOCK`]) with the next block of sound.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]);
}

/// An effect that lives outside the built-in ones, such as a plugin. A
/// track's sound is passed through it one block at a time, on the audio thread.
pub trait ExternalEffect: Send {
    /// Changes the sound in `left` and `right` (same length, at most [`BLOCK`]) in place.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]);
}

/// Marks a synth voice that no held-down key is waiting on.
const NO_KEY: u8 = 255;

/// A note an outside instrument is holding, so it can be let go on time.
#[derive(Clone, Copy)]
struct ExternalNote {
    active: bool,
    /// Id of the track (and so of the instrument) playing it.
    id: u32,
    pitch: u8,
    /// Frames until the note ends.
    remaining: f64,
}

/// Steps in the longest pattern.
const MAX_STEPS: usize = STEPS * MAX_PATTERN_BARS;

#[derive(Clone, Copy)]
pub struct NoteState {
    pub pitch: u8,
    pub start: u8,
    pub length: u8,
    pub velocity: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Drum,
    Synth,
    /// Notes are played by an outside instrument (see [`External`]).
    Plugin,
}

/// One track's content for one pattern slot.
#[derive(Clone, Copy)]
pub struct ClipState {
    /// A [`step`] kind per step.
    pub steps: [u8; MAX_STEPS],
    pub note_count: usize,
    pub notes: [NoteState; MAX_NOTES],
}

/// Marks a bar of the song grid where a track is silent.
pub const NO_PATTERN: u8 = u8::MAX;

#[derive(Clone, Copy)]
pub struct TrackState {
    pub kind: Kind,
    pub volume: f32,
    /// Whether the track is kept from starting new sounds (muted, or left out by a solo elsewhere).
    pub muted: bool,
    /// Left/right position, -1 to 1.
    pub pan: f32,
    /// Pitch shift in semitones.
    pub tune: i8,
    pub fx: Fx,
    pub wobble: Wobble,
    pub sweeps: [Sweep; MAX_SWEEPS],
    pub sweep_count: usize,
    pub sound: usize,
    /// Whether this track's hits make pumped tracks dip.
    pub is_kick: bool,
    /// Id of the outside instrument that plays this track (the track's own id), or 0.
    pub external: u32,
    /// Id of the outside effect this track's sound passes through (also the track's id), or 0.
    pub effect: u32,
    /// How much of the sound comes from that effect, 0 to 1.
    pub effect_amount: f32,
    pub synth: SynthParams,
    pub clips: [ClipState; PATTERNS],
    /// Pattern played in each bar of the song, or [`NO_PATTERN`].
    pub song: [u8; SONG_BARS],
}

/// What the sequencer plays: one pattern on repeat, or the whole song.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Loop(usize),
    Song,
}

/// A fixed-size copy of everything the audio thread needs from a project.
/// It is large (about 150 KB), so it travels in a `Box`: the audio thread
/// swaps the pointer and hands the old one back to be freed elsewhere.
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub bpm: f32,
    /// Shuffle, 0 to 1: how late every second step is played.
    pub swing: f32,
    /// Human feel, 0 to 1.
    pub humanize: f32,
    /// Settings of the shared echo and reverb.
    pub mix: crate::project::Mix,
    pub track_count: usize,
    /// Length of each pattern in bars (1, 2 or 4).
    pub pattern_bars: [usize; PATTERNS],
    /// Song length in bars (up to the last block in the grid).
    pub song_bars: usize,
    pub tracks: [TrackState; MAX_TRACKS],
}

impl From<&Project> for Snapshot {
    fn from(project: &Project) -> Self {
        let empty = ClipState {
            steps: [step::OFF; MAX_STEPS],
            note_count: 0,
            notes: [NoteState { pitch: 0, start: 0, length: 0, velocity: 0.0 }; MAX_NOTES],
        };
        let silent = TrackState {
            kind: Kind::Drum,
            volume: 0.0,
            muted: true,
            pan: 0.0,
            tune: 0,
            fx: Fx::default(),
            wobble: Wobble::default(),
            sweeps: [Sweep { what: SweepTarget::Volume, from_bar: 0, until_bar: 1, from: 1.0, to: 1.0 }; MAX_SWEEPS],
            sweep_count: 0,
            sound: 0,
            is_kick: false,
            external: 0,
            effect: 0,
            effect_amount: 1.0,
            synth: SynthParams::default(),
            clips: [empty; PATTERNS],
            song: [NO_PATTERN; SONG_BARS],
        };
        let mut tracks = [silent; MAX_TRACKS];
        let track_count = project.tracks.len().min(MAX_TRACKS);
        let any_solo = project.tracks.iter().any(|t| t.solo);
        for (slot, track) in tracks.iter_mut().zip(&project.tracks) {
            slot.volume = track.volume;
            // With a solo anywhere, every track that is not soloed sits out.
            slot.muted = track.muted || (any_solo && !track.solo);
            slot.pan = track.pan;
            slot.tune = track.tune;
            slot.fx = track.fx;
            slot.wobble = track.wobble;
            slot.sweep_count = track.sweeps.len().min(MAX_SWEEPS);
            slot.sweeps[..slot.sweep_count].copy_from_slice(&track.sweeps[..slot.sweep_count]);
            slot.effect = if track.effect.is_some() { track.id } else { 0 };
            slot.effect_amount = track.effect_amount;
            for (dst, src) in slot.song.iter_mut().zip(&track.song) {
                *dst = src.map_or(NO_PATTERN, |pattern| pattern as u8);
            }
            match &track.source {
                Source::Drum { sound, steps } => {
                    slot.kind = Kind::Drum;
                    slot.sound = sound.index();
                    slot.is_kick = sound.is_kick();
                    for (clip, steps) in slot.clips.iter_mut().zip(steps) {
                        for (dst, src) in clip.steps.iter_mut().zip(steps) {
                            *dst = *src;
                        }
                    }
                }
                Source::Synth { synth, notes, plugin } => {
                    // With a plugin, the track's id doubles as the plugin instance's id.
                    slot.kind = if plugin.is_some() { Kind::Plugin } else { Kind::Synth };
                    slot.external = if plugin.is_some() { track.id } else { 0 };
                    slot.synth = *synth;
                    for (clip, notes) in slot.clips.iter_mut().zip(notes) {
                        clip.note_count = notes.len().min(MAX_NOTES);
                        for (dst, src) in clip.notes.iter_mut().zip(notes) {
                            *dst = NoteState {
                                pitch: src.pitch,
                                start: src.start as u8,
                                length: src.length as u8,
                                velocity: src.velocity,
                            };
                        }
                    }
                }
            }
        }
        let mut pattern_bars = [1; PATTERNS];
        for (dst, src) in pattern_bars.iter_mut().zip(&project.pattern_bars) {
            *dst = (*src as usize).clamp(1, MAX_PATTERN_BARS);
        }
        Snapshot { bpm: project.bpm, swing: project.swing, humanize: project.humanize, mix: project.mix, pattern_bars, track_count, song_bars: project.song_bars(), tracks }
    }
}

#[derive(Clone, Copy)]
struct DrumVoice {
    /// Mixer channel: a track slot, or [`DRY`].
    track: usize,
    sound: usize,
    /// Where in the sound we are. A fraction, because tuned sounds are read faster or slower.
    pos: f64,
    /// How far `pos` moves per frame: 1 at the sound's own pitch.
    rate: f64,
    /// Loudness of this hit (an accent, a ghost note); the track's volume is applied live on top.
    gain: f32,
    active: bool,
    /// Frames to wait before the hit starts (human feel).
    wait: u32,
    /// What the hit's loudness is multiplied by every frame: 1 normally, less once it has been cut off.
    fade: f32,
}

#[derive(Clone, Copy)]
struct SynthVoice {
    active: bool,
    /// Slot of the track this voice belongs to; its knobs are read live.
    track: usize,
    /// Phase increment per frame (frequency / sample rate).
    step: f32,
    /// Where `step` is heading; differs from it only while sliding.
    target_step: f32,
    /// How hard the note was played (0 to 1), and the gain that follows from it.
    velocity: f32,
    level: f32,
    /// Falls from 1 to 0 after each note start; opens the filter (Bite).
    bite: f32,
    /// Counts frames until the filter is next re-tuned.
    control: u32,
    a1: f32,
    a2: f32,
    a3: f32,
    /// Plucked string: how many frames one vibration takes, and where in it we are.
    string_len: usize,
    string_pos: usize,
    /// Where the deep layer an octave below (Sub) is in its wave.
    sub_phase: f32,
    phase: f32,
    /// Phases of the two detuned copies used by Thickness.
    phase_up: f32,
    phase_down: f32,
    /// Falls from 1 towards the sustain level while a note is held (Pluck).
    body: f32,
    /// Frames left until the key is "let go" and the note starts fading.
    gate: f64,
    env: f32,
    age: u32,
    // Filter memory.
    ic1: f32,
    ic2: f32,
    /// The key being held down on a keyboard that this voice sounds for, or [`NO_KEY`].
    key: u8,
}

/// Per-track synth settings converted to per-frame numbers, once per block.
#[derive(Clone, Copy, Default)]
struct SynthCoefs {
    attack_step: f32,
    release_factor: f32,
    gain: f32,
    /// Level of each detuned copy, and how far apart they are tuned.
    thick: f32,
    detune: f32,
    /// Level a held note settles at, and how fast it gets there.
    sustain: f32,
    body_factor: f32,
    /// Resting filter cutoff in Hz, and how little the filter rings (low = squelchy).
    cutoff: f32,
    damping: f32,
    /// How many octaves Bite opens the filter, and how fast it closes again.
    bite_octaves: f32,
    bite_factor: f32,
    /// Plucked string: how much of the vibration survives each trip along the string.
    string_keep: f32,
    /// Slide: one note at a time, bending towards each new pitch at this rate.
    glide: bool,
    glide_rate: f32,
    /// Levels of the deep layer an octave below, and of the hiss layer.
    sub: f32,
    noise: f32,
}

/// A drum roll in progress: the rest of the quick hits inside one step.
#[derive(Clone, Copy, Default)]
struct Roll {
    remaining: u8,
    sound: usize,
    gain: f32,
    /// Frames between hits, and frames until the next one.
    interval: f64,
    countdown: f64,
}

/// Per-track effect settings converted to gains, once per block.
#[derive(Clone, Copy, Default)]
struct FxCoefs {
    pump: f32,
    pan_left: f32,
    pan_right: f32,
    /// Tone and character settings (cuts, bass, treble, squash, chorus, crush), if any are on.
    shape: Shape,
    shaped: bool,
    driven: bool,
    drive_in: f32,
    drive_out: f32,
    echo: f32,
    reverb: f32,
}

impl FxCoefs {
    fn of(fx: &Fx, pan: f32) -> Self {
        let drive_in = 1.0 + fx.drive * 12.0;
        let shape = Shape {
            crush: fx.crush,
            low_cut: fx.low_cut,
            high_cut: fx.high_cut,
            bass: fx.bass,
            treble: fx.treble,
            squash: fx.squash,
            chorus: fx.chorus,
            mid: fx.mid,
            flanger: fx.flanger,
            phaser: fx.phaser,
            width: fx.width,
        };
        FxCoefs {
            pump: fx.pump,
            // The middle is full level on both sides; turning one way fades the other side out.
            pan_left: (1.0 - pan).min(1.0),
            pan_right: (1.0 + pan).min(1.0),
            shape,
            shaped: !shape.is_off(),
            driven: fx.drive > 0.0,
            drive_in,
            // Keeps peaks in check as the sound is pushed harder.
            drive_out: 0.6 + 0.4 / drive_in,
            echo: fx.echo * fx.echo,
            reverb: fx.reverb * fx.reverb,
        }
    }
}

pub struct Sequencer {
    bank: Arc<SoundBank>,
    sample_rate: f64,
    snapshot: Box<Snapshot>,
    drums: [DrumVoice; DRUM_VOICES],
    synths: [SynthVoice; SYNTH_VOICES],
    coefs: [SynthCoefs; MAX_TRACKS],
    fx: [FxCoefs; MAX_TRACKS],
    echo: Echo,
    reverb: Reverb,
    /// Pump: jumps to 1 when a kick hits and falls back; `duck` follows it smoothly.
    duck_target: f32,
    duck: f32,
    duck_release: f32,
    duck_attack: f32,
    /// One slot per track for a roll that is still playing out.
    rolls: [Roll; MAX_TRACKS],
    rolling: bool,
    /// State of the hiss generator used by the Noise shape.
    noise: u32,
    /// One vibrating string per synth voice, for the plucked-string shape.
    strings: Vec<Vec<f32>>,
    /// Outside instruments, each with the id of the track it plays.
    externals: [Option<(u32, Box<dyn External>)>; MAX_TRACKS],
    /// What each outside instrument played in the current block.
    external_left: Vec<Vec<f32>>,
    external_right: Vec<Vec<f32>>,
    /// For each track slot, which entry of `externals` plays it (or [`NO_EXTERNAL`]).
    external_for: [usize; MAX_TRACKS],
    external_notes: [ExternalNote; EXTERNAL_NOTES],
    /// Outside effects, each with the id of the track it works on.
    effects: [Option<(u32, Box<dyn ExternalEffect>)>; MAX_TRACKS],
    /// For each track slot, which entry of `effects` it passes through (or [`NO_EXTERNAL`]).
    effect_for: [usize; MAX_TRACKS],
    /// The current block of every track's sound (plus one for previews),
    /// kept apart so effects can work on a track before it is mixed in.
    mix_left: Vec<Vec<f32>>,
    mix_right: Vec<Vec<f32>>,
    /// How far pumped tracks dip, for every frame of the current block.
    duck_block: Vec<f32>,
    /// Set by Stop: let go of every note an outside instrument is holding.
    release_externals: bool,
    /// Metronome: a tick on every beat while playing.
    click: bool,
    click_sound: usize,
    /// A track's sound before its effect plugin, for blending the two.
    plain_left: [f32; BLOCK],
    plain_right: [f32; BLOCK],
    /// Which sounds are the closed and the open hi-hat, for cutting one off with the other.
    hat_closed: usize,
    hat_open: usize,
    /// The voice the latest synth note went to.
    last_voice: usize,
    playing: bool,
    mode: Mode,
    next_step: usize,
    /// Bar of the song that `next_step` belongs to (song mode only).
    next_bar: usize,
    /// Which bar of a multi-bar pattern is playing (repeat mode only).
    loop_bar: usize,
    frames_until_step: f64,
    playhead: i32,
    playhead_bar: i32,
    /// Bars of the song to keep repeating (from, up to but not including), if any.
    song_loop: Option<(usize, usize)>,
    /// Each track's tone and character effects.
    shapers: Vec<Shaper>,
    /// How much sound each track has put out since the levels were last taken.
    levels: [f64; MAX_TRACKS],
    level_frames: u64,
    /// Steps gone by since playback started, which keeps wobbles in time.
    clock: f64,
    /// What sweeps and volume wobbles turn each track down to in this block, and in the one before.
    move_gain: [f32; MAX_TRACKS],
    prev_gain: [f32; MAX_TRACKS],
    /// Set when playback starts, so levels jump to where they belong instead of gliding there.
    snap_gain: bool,
}

/// Smooths the sharp edge of a saw or square wave so high notes don't sound harsh.
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        2.0 * x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}

fn oscillator(wave: Wave, phase: f32, dt: f32, strike: f32) -> f32 {
    match wave {
        Wave::Saw => 2.0 * phase - 1.0 - poly_blep(phase, dt),
        Wave::Square => {
            let raw = if phase < 0.5 { 1.0 } else { -1.0 };
            raw + poly_blep(phase, dt) - poly_blep((phase + 0.5).fract(), dt)
        }
        Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
        Wave::Sine => (phase * TAU).sin(),
        Wave::Pulse => {
            // On for a quarter of the time. The 0.5 keeps it centred around zero.
            let raw = if phase < 0.25 { 1.0 } else { -1.0 };
            raw + poly_blep(phase, dt) - poly_blep((phase + 0.75).fract(), dt) + 0.5
        }
        Wave::Organ => {
            let p = phase * TAU;
            (p.sin() + 0.6 * (2.0 * p).sin() + 0.4 * (3.0 * p).sin() + 0.25 * (4.0 * p).sin()) * 0.5
        }
        // Two flavours of FM: one tone bends the shape of another. `strike`
        // is 1 at the start of a note and fades, so they start bright and mellow out.
        Wave::Epiano => {
            let p = phase * TAU;
            (p + (0.3 + 2.2 * strike) * p.sin()).sin()
        }
        Wave::Bell => {
            let p = phase * TAU;
            (2.0 * p + (1.0 + 3.0 * strike) * (7.0 * p).sin()).sin()
        }
        // These keep state of their own, so the voice loop makes them itself.
        Wave::Cowbell | Wave::Noise | Wave::String => 0.0,
    }
}

impl Sequencer {
    pub fn new(bank: Arc<SoundBank>, sample_rate: f32, snapshot: Box<Snapshot>) -> Self {
        Sequencer {
            bank,
            sample_rate: sample_rate as f64,
            snapshot,
            drums: [DrumVoice { track: DRY, sound: 0, pos: 0.0, rate: 1.0, gain: 0.0, active: false, wait: 0, fade: 1.0 }; DRUM_VOICES],
            synths: [SynthVoice {
                active: false,
                track: 0,
                step: 0.0,
                target_step: 0.0,
                velocity: 0.0,
                level: 0.0,
                bite: 0.0,
                control: 0,
                a1: 0.0,
                a2: 0.0,
                a3: 0.0,
                string_len: 2,
                string_pos: 0,
                sub_phase: 0.0,
                phase: 0.0,
                phase_up: 0.0,
                phase_down: 0.0,
                body: 1.0,
                gate: 0.0,
                env: 0.0,
                age: 0,
                ic1: 0.0,
                ic2: 0.0,
            key: NO_KEY,
            }; SYNTH_VOICES],
            coefs: [SynthCoefs::default(); MAX_TRACKS],
            fx: [FxCoefs::default(); MAX_TRACKS],
            echo: Echo::new(sample_rate, MAX_ECHO_SECONDS),
            reverb: Reverb::new(sample_rate),
            duck_target: 0.0,
            duck: 0.0,
            duck_release: (-1.0 / (PUMP_SECONDS * sample_rate)).exp(),
            // A few milliseconds of fade so the dip itself does not click.
            duck_attack: 1.0 - (-1.0 / (0.004 * sample_rate)).exp(),
            rolls: [Roll::default(); MAX_TRACKS],
            rolling: false,
            noise: 0x2545_F491,
            // Long enough for the lowest note the app can play (about 15 Hz).
            strings: (0..SYNTH_VOICES).map(|_| vec![0.0; (sample_rate / 15.0) as usize + 4]).collect(),
            externals: std::array::from_fn(|_| None),
            external_left: (0..MAX_TRACKS).map(|_| vec![0.0; BLOCK]).collect(),
            external_right: (0..MAX_TRACKS).map(|_| vec![0.0; BLOCK]).collect(),
            external_for: [NO_EXTERNAL; MAX_TRACKS],
            external_notes: [ExternalNote { active: false, id: 0, pitch: 0, remaining: 0.0 }; EXTERNAL_NOTES],
            effects: std::array::from_fn(|_| None),
            effect_for: [NO_EXTERNAL; MAX_TRACKS],
            mix_left: (0..=MAX_TRACKS).map(|_| vec![0.0; BLOCK]).collect(),
            mix_right: (0..=MAX_TRACKS).map(|_| vec![0.0; BLOCK]).collect(),
            duck_block: vec![0.0; BLOCK],
            release_externals: false,
            click: false,
            click_sound: crate::project::Sound::Clave.index(),
            plain_left: [0.0; BLOCK],
            plain_right: [0.0; BLOCK],
            hat_closed: crate::project::Sound::HatClosed.index(),
            hat_open: crate::project::Sound::HatOpen.index(),
            last_voice: 0,
            playing: false,
            mode: Mode::Loop(0),
            next_step: 0,
            next_bar: 0,
            loop_bar: 0,
            frames_until_step: 0.0,
            playhead: -1,
            playhead_bar: -1,
            song_loop: None,
            shapers: (0..MAX_TRACKS).map(|_| Shaper::new(sample_rate)).collect(),
            levels: [0.0; MAX_TRACKS],
            level_frames: 0,
            clock: 0.0,
            move_gain: [1.0; MAX_TRACKS],
            prev_gain: [1.0; MAX_TRACKS],
            snap_gain: true,
        }
    }

    /// Swaps in a new picture of the song and returns the old one, so the
    /// caller can free it away from the audio thread.
    pub fn set_snapshot(&mut self, snapshot: Box<Snapshot>) -> Box<Snapshot> {
        std::mem::replace(&mut self.snapshot, snapshot)
    }

    /// Starts playing from the top: one pattern on repeat, or the song.
    pub fn play(&mut self, mode: Mode) {
        self.play_from(mode, 0, None);
    }

    /// Starts playing. In song mode, `bar` is where to start, and `repeat`
    /// (from, up to but not including) keeps going round those bars.
    pub fn play_from(&mut self, mode: Mode, bar: usize, repeat: Option<(usize, usize)>) {
        self.song_loop = repeat.filter(|(from, to)| from < to && *from < SONG_BARS);
        self.mode = match mode {
            Mode::Loop(pattern) => Mode::Loop(pattern.min(PATTERNS - 1)),
            Mode::Song => Mode::Song,
        };
        self.playing = true;
        self.next_step = 0;
        self.next_bar = bar.min(SONG_BARS - 1);
        self.loop_bar = 0;
        self.frames_until_step = 0.0;
        self.clock = if self.mode == Mode::Song { (self.next_bar * STEPS) as f64 } else { 0.0 };
        self.snap_gain = true;
    }

    /// The average level of each track slot since this was last called, as
    /// mean squared output (0 is silence), and how many frames that covers.
    pub fn take_levels(&mut self) -> ([f64; MAX_TRACKS], u64) {
        let frames = std::mem::take(&mut self.level_frames);
        let mut levels = std::mem::take(&mut self.levels);
        for level in &mut levels {
            *level /= (frames.max(1) * 2) as f64;
        }
        (levels, frames)
    }

    /// Switches which pattern is repeating, without restarting. Ignored in song mode.
    pub fn set_loop(&mut self, pattern: usize) {
        if let Mode::Loop(_) = self.mode {
            self.mode = Mode::Loop(pattern.min(PATTERNS - 1));
        }
    }

    /// Stops the sequencer. Drum hits ring out; held synth notes are let go.
    pub fn stop(&mut self) {
        self.playing = false;
        self.rolls = [Roll::default(); MAX_TRACKS];
        self.rolling = false;
        self.playhead = -1;
        self.playhead_bar = -1;
        for voice in &mut self.synths {
            voice.gate = 0.0;
        }
        self.release_externals = true;
    }

    /// Connects an outside instrument to the track with this id, or removes
    /// it (`None`). Returns whatever was there before, so the caller can free
    /// it away from the audio thread.
    pub fn set_external(&mut self, id: u32, instrument: Option<Box<dyn External>>) -> Option<Box<dyn External>> {
        let existing = self.externals.iter().position(|e| matches!(e, Some((other, _)) if *other == id));
        let slot = existing.or_else(|| self.externals.iter().position(Option::is_none));
        // Notes the old instrument was holding belong to it; forget them.
        for note in self.external_notes.iter_mut().filter(|n| n.id == id) {
            note.active = false;
        }
        let Some(slot) = slot else { return instrument };
        let old = self.externals[slot].take().map(|(_, old)| old);
        self.externals[slot] = instrument.map(|new| (id, new));
        old
    }

    /// Connects an outside effect to the track with this id, or removes it
    /// (`None`). Returns whatever was there before, to be freed elsewhere.
    pub fn set_effect(&mut self, id: u32, effect: Option<Box<dyn ExternalEffect>>) -> Option<Box<dyn ExternalEffect>> {
        let existing = self.effects.iter().position(|e| matches!(e, Some((other, _)) if *other == id));
        let Some(slot) = existing.or_else(|| self.effects.iter().position(Option::is_none)) else { return effect };
        let old = self.effects[slot].take().map(|(_, old)| old);
        self.effects[slot] = effect.map(|new| (id, new));
        old
    }

    /// Which pattern a track plays at the coming step and where in it, or
    /// `None` if it has nothing there. `bar` is the song bar (song mode only).
    fn locate(&self, track: &TrackState, bar: usize) -> Option<(usize, usize)> {
        let (pattern, bars_in) = match self.mode {
            Mode::Loop(pattern) => (pattern, self.loop_bar),
            Mode::Song => {
                // A run of the same letter plays a long pattern's bars in
                // order, so count how far back this run started.
                let pattern = track.song[bar];
                let mut run = 0;
                while run < bar && track.song[bar - run - 1] == pattern {
                    run += 1;
                }
                (pattern as usize, run)
            }
        };
        if track.muted || pattern >= PATTERNS {
            return None;
        }
        Some((pattern, (bars_in % self.snapshot.pattern_bars[pattern]) * STEPS + self.next_step))
    }

    /// The song bar the coming step belongs to.
    fn coming_bar(&self) -> usize {
        // The song may have been shortened while playing; wrap if so.
        let song_bars = self.snapshot.song_bars.clamp(1, SONG_BARS);
        if self.next_bar < song_bars { self.next_bar } else { 0 }
    }

    /// Runs the outside instruments for one block of `frames`: ends notes that
    /// are due, starts the ones on a step that begins inside this block, and
    /// collects what the instruments play.
    fn run_externals(&mut self, frames: usize) {
        self.external_for = [NO_EXTERNAL; MAX_TRACKS];
        if self.externals.iter().all(Option::is_none) {
            return;
        }
        for i in 0..self.snapshot.track_count {
            let track = &self.snapshot.tracks[i];
            if track.kind == Kind::Plugin {
                let found = self.externals.iter().position(|e| matches!(e, Some((id, _)) if *id == track.external));
                self.external_for[i] = found.unwrap_or(NO_EXTERNAL);
            }
        }

        // Notes that end in this block (or all of them, after Stop).
        let release_all = std::mem::take(&mut self.release_externals);
        for note in self.external_notes.iter_mut().filter(|n| n.active) {
            let due = release_all || note.remaining < frames as f64;
            if !due {
                note.remaining -= frames as f64;
                continue;
            }
            note.active = false;
            let offset = if release_all { 0 } else { note.remaining.max(0.0) as usize };
            if let Some((_, instrument)) = self.externals.iter_mut().flatten().find(|(id, _)| *id == note.id) {
                instrument.note_off(note.pitch, offset);
            }
        }

        // Notes on a step that starts inside this block. The step itself is
        // fired by the main loop when it reaches the same frame.
        let offset = self.frames_until_step.max(0.0).ceil() as usize;
        if self.playing && offset < frames {
            let bar = self.coming_bar();
            let step_frames = Self::frames_per_step(self.sample_rate, self.snapshot.bpm);
            for i in 0..self.snapshot.track_count {
                let slot = self.external_for[i];
                if slot == NO_EXTERNAL {
                    continue;
                }
                let track = &self.snapshot.tracks[i];
                let Some((pattern, index)) = self.locate(track, bar) else { continue };
                let clip = &track.clips[pattern];
                let Some((id, instrument)) = self.externals[slot].as_mut() else { continue };
                for note in clip.notes[..clip.note_count].iter().filter(|n| n.start as usize == index) {
                    let pitch = (note.pitch as i16 + track.tune as i16).clamp(0, 127) as u8;
                    instrument.note_on(pitch, note.velocity, offset);
                    // Let go slightly early so repeated notes stay separate.
                    let end = offset as f64 + note.length as f64 * step_frames * 0.95;
                    if end < frames as f64 {
                        // A very short note that ends inside this same block.
                        instrument.note_off(pitch, end as usize);
                        continue;
                    }
                    // Counted from the start of the next block, since this one is already under way.
                    let held = ExternalNote { active: true, id: *id, pitch, remaining: end - frames as f64 };
                    match self.external_notes.iter_mut().find(|n| !n.active) {
                        Some(free) => *free = held,
                        // Nowhere to remember it, so end it at once rather than leave it stuck on.
                        None => instrument.note_off(pitch, offset),
                    }
                }
            }
        }

        for (slot, external) in self.externals.iter_mut().enumerate() {
            if let Some((_, instrument)) = external {
                instrument.render(&mut self.external_left[slot][..frames], &mut self.external_right[slot][..frames]);
            }
        }
    }

    /// The step currently sounding, or -1 when stopped.
    pub fn playhead(&self) -> i32 {
        self.playhead
    }

    /// The song bar currently sounding, or -1 when stopped or repeating a pattern.
    pub fn playhead_bar(&self) -> i32 {
        self.playhead_bar
    }

    /// How far through the sounding step playback is, from 0 to 1.
    pub fn step_progress(&self) -> f32 {
        if self.playhead < 0 {
            return 0.0;
        }
        let length = self.step_frames(self.playhead as usize % STEPS).max(1.0);
        (1.0 - self.frames_until_step / length).clamp(0.0, 1.0) as f32
    }

    /// Number of audio frames one step (a 16th note) lasts at this tempo.
    pub fn frames_per_step(sample_rate: f64, bpm: f32) -> f64 {
        sample_rate * 60.0 / bpm as f64 / 4.0
    }

    /// Plays a drum sound once, without effects (used for previews).
    pub fn trigger(&mut self, sound: usize, gain: f32) {
        self.hit(DRY, sound, gain);
    }

    /// The next number from 0 to 1 in a fixed, repeatable sequence.
    fn random(&mut self) -> f32 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        self.noise as f32 / u32::MAX as f32
    }

    /// Plays a drum sound once on the mixer channel `track`.
    fn hit(&mut self, track: usize, sound: usize, gain: f32) {
        // Prefer a free voice; otherwise steal the one closest to finishing.
        let slot = self.drums.iter().position(|v| !v.active).unwrap_or_else(|| {
            let mut oldest = 0;
            for (i, v) in self.drums.iter().enumerate() {
                if v.pos > self.drums[oldest].pos {
                    oldest = i;
                }
            }
            oldest
        });
        // Tuning a drum plays its sound faster (higher) or slower (lower).
        let rate = match self.snapshot.tracks.get(track) {
            Some(state) => 2f64.powf(state.tune as f64 / 12.0),
            None => 1.0,
        };
        // A closed hi-hat cuts off an open one that is still ringing, as on a real pair of cymbals.
        if sound == self.hat_closed {
            let open = self.hat_open;
            for voice in self.drums.iter_mut().filter(|v| v.active && v.sound == open && v.track != DRY) {
                voice.fade = 0.994;
            }
        }
        // Human feel: a little louder or softer, and up to a hundredth of a second late.
        let loose = if track == DRY { 0.0 } else { self.snapshot.humanize };
        let (gain, wait) = if loose > 0.0 {
            let (a, b) = (self.random(), self.random());
            (gain * (1.0 + (a - 0.5) * 0.7 * loose), (b * loose * 0.012 * self.sample_rate as f32) as u32)
        } else {
            (gain, 0)
        };
        self.drums[slot] = DrumVoice { track, sound, pos: 0.0, rate, gain, active: true, wait, fade: 1.0 };
    }

    /// A key goes down on a keyboard: the track in slot `track` sounds until
    /// [`Sequencer::live_off`] says the key came up. A drum track just plays its hit.
    pub fn live_on(&mut self, track: usize, pitch: u8, velocity: f32) {
        if track >= self.snapshot.track_count {
            return;
        }
        let state = &self.snapshot.tracks[track];
        match state.kind {
            Kind::Drum => {
                let (sound, is_kick) = (state.sound, state.is_kick);
                self.hit(track, sound, (velocity / DEFAULT_VELOCITY).powi(2).clamp(0.1, 1.7));
                if is_kick {
                    self.duck_target = 1.0;
                }
            }
            Kind::Plugin => {
                let (id, tuned) = (state.external, (pitch as i16 + state.tune as i16).clamp(0, 127) as u8);
                if let Some((_, instrument)) = self.externals.iter_mut().flatten().find(|(e, _)| *e == id) {
                    instrument.note_on(tuned, velocity, 0);
                }
            }
            Kind::Synth => {
                // Held "for ever": a minute is longer than anyone leans on a key.
                self.note_on(track, pitch, 60.0, velocity);
                self.synths[self.last_voice].key = pitch;
            }
        }
    }

    /// The key came up: the note started by [`Sequencer::live_on`] fades out.
    pub fn live_off(&mut self, track: usize, pitch: u8) {
        if track >= self.snapshot.track_count {
            return;
        }
        let state = &self.snapshot.tracks[track];
        match state.kind {
            Kind::Drum => {}
            Kind::Plugin => {
                let (id, tuned) = (state.external, (pitch as i16 + state.tune as i16).clamp(0, 127) as u8);
                if let Some((_, instrument)) = self.externals.iter_mut().flatten().find(|(e, _)| *e == id) {
                    instrument.note_off(tuned, 0);
                }
            }
            Kind::Synth => {
                for voice in self.synths.iter_mut().filter(|v| v.active && v.track == track && v.key == pitch) {
                    voice.gate = 0.0;
                    voice.key = NO_KEY;
                }
            }
        }
    }

    /// Starts a synth note on the track in slot `track`, held for `seconds`
    /// and played at `velocity` (0 to 1).
    pub fn note_on(&mut self, track: usize, pitch: u8, seconds: f64, velocity: f32) {
        if track >= MAX_TRACKS {
            return;
        }
        let synth = self.snapshot.tracks[track].synth;
        let tune = self.snapshot.tracks[track].tune as f64;
        let freq = 440.0 * 2f64.powf((pitch as f64 + tune - 69.0) / 12.0 + synth.octave as f64);
        let step = (freq / self.sample_rate) as f32;
        let gate = seconds * self.sample_rate;
        // The usual loudness plays at full level; accents go above it.
        let level = (velocity / DEFAULT_VELOCITY).powi(2);

        // With Slide on, the track plays one note at a time: the voice that is
        // already sounding bends to the new pitch instead of a new one starting.
        // (A plucked string cannot bend like that, so it always starts a new voice.)
        if (synth.glide > 0.0 || synth.mono) && synth.wave != Wave::String {
            if let Some(voice) = self.synths.iter_mut().find(|v| v.active && v.track == track) {
                let tied = voice.gate > 0.0;
                voice.target_step = step;
                if synth.glide == 0.0 {
                    // One note at a time without slide: jump straight to the new note.
                    voice.step = step;
                }
                voice.gate = gate;
                voice.velocity = velocity;
                voice.level = level;
                voice.key = NO_KEY;
                if !tied {
                    // The last note had ended, so this one gets a fresh start.
                    voice.body = 1.0;
                    voice.bite = 1.0;
                    voice.control = 0;
                }
                self.last_voice = self.synths.iter().position(|v| v.active && v.track == track).unwrap_or(0);
                return;
            }
        }

        let slot = self.synths.iter().position(|v| !v.active).unwrap_or_else(|| {
            let mut oldest = 0;
            for (i, v) in self.synths.iter().enumerate() {
                if v.age > self.synths[oldest].age {
                    oldest = i;
                }
            }
            oldest
        });
        // Pluck the string: fill one vibration's worth with a burst of noise,
        // which the string then smooths into a tone as it rings.
        let mut string_len = 2;
        if synth.wave == Wave::String {
            let string = &mut self.strings[slot];
            string_len = ((1.0 / step).round() as usize).clamp(2, string.len());
            let mut sum = 0.0;
            for sample in &mut string[..string_len] {
                self.noise ^= self.noise << 13;
                self.noise ^= self.noise >> 17;
                self.noise ^= self.noise << 5;
                *sample = (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
                sum += *sample;
            }
            // Centre the burst, or the string would sit off to one side.
            let mean = sum / string_len as f32;
            for sample in &mut string[..string_len] {
                *sample -= mean;
            }
        }
        self.last_voice = slot;
        self.synths[slot] = SynthVoice {
            active: true,
            track,
            step,
            target_step: step,
            velocity,
            level,
            bite: 1.0,
            control: 0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
            string_len,
            string_pos: 0,
            sub_phase: 0.0,
            phase: 0.0,
            // The copies start out of step with the main wave so they don't just add up.
            phase_up: 0.33,
            phase_down: 0.67,
            body: 1.0,
            gate,
            env: 0.0,
            age: 0,
            ic1: 0.0,
            ic2: 0.0,
            key: NO_KEY,
        };
    }

    /// How long a step lasts, in frames. With swing, steps come in long-short
    /// pairs: the first of each pair is stretched and the second squeezed, so
    /// every second hit lands late while the beat itself stays put.
    fn step_frames(&self, step: usize) -> f64 {
        let straight = Self::frames_per_step(self.sample_rate, self.snapshot.bpm);
        let lean = self.snapshot.swing as f64 / 3.0;
        straight * if step % 2 == 0 { 1.0 + lean } else { 1.0 - lean }
    }

    /// Switches the metronome on or off.
    pub fn set_click(&mut self, on: bool) {
        self.click = on;
    }

    /// Plays the current step. `frames` is how long it lasts, for spacing out rolls.
    fn fire_step(&mut self, frames: f64) {
        let step = self.next_step;
        if self.click && step % 4 == 0 {
            // Louder on the first beat of the bar, so you can hear where it starts.
            self.hit(DRY, self.click_sound, if step == 0 { 0.9 } else { 0.45 });
        }
        let song_bars = self.snapshot.song_bars.clamp(1, SONG_BARS);
        let bar = self.coming_bar();
        let step_seconds = 60.0 / self.snapshot.bpm as f64 / 4.0;
        let pattern_bars = self.snapshot.pattern_bars;

        for i in 0..self.snapshot.track_count {
            let track = &self.snapshot.tracks[i];
            let Some((pattern, index)) = self.locate(track, bar) else { continue };
            let (kind, sound) = (track.kind, track.sound);
            let clip = &track.clips[pattern];
            match kind {
                Kind::Drum => {
                    let kind = clip.steps[index];
                    if kind != step::OFF {
                        let is_kick = track.is_kick;
                        // The track's volume is applied while the hit sounds, so it can still be changed.
                        let base = 1.0;
                        let (gain, hits) = match kind {
                            step::LOUD => (base * 1.7, 1),
                            step::SOFT => (base * 0.3, 1),
                            step::DOUBLE => (base * 0.8, 2),
                            step::TRIPLE => (base * 0.8, 3),
                            step::QUAD => (base * 0.8, 4),
                            _ => (base, 1),
                        };
                        self.hit(i, sound, gain);
                        if hits > 1 {
                            let interval = frames / hits as f64;
                            self.rolls[i] = Roll { remaining: hits - 1, sound, gain, interval, countdown: interval };
                            self.rolling = true;
                        }
                        if is_kick {
                            self.duck_target = 1.0;
                        }
                    }
                }
                // Outside instruments got their notes at the start of this block.
                Kind::Plugin => {}
                Kind::Synth => {
                    for n in 0..clip.note_count {
                        let note = self.snapshot.tracks[i].clips[pattern].notes[n];
                        if note.start as usize == index {
                            // Let go slightly early so repeated notes stay separate.
                            let seconds = note.length as f64 * step_seconds * 0.95;
                            let loose = self.snapshot.humanize;
                            let velocity = if loose > 0.0 { (note.velocity * (1.0 + (self.random() - 0.5) * 0.5 * loose)).clamp(0.05, 1.0) } else { note.velocity };
                            self.note_on(i, note.pitch, seconds, velocity);
                        }
                    }
                }
            }
        }

        // In repeat mode the playhead counts through the whole pattern (up to 64 steps).
        let loop_bars = match self.mode {
            Mode::Loop(pattern) => pattern_bars[pattern],
            Mode::Song => 1,
        };
        self.playhead = ((self.loop_bar % loop_bars) * STEPS + step) as i32;
        self.playhead_bar = if self.mode == Mode::Song { bar as i32 } else { -1 };
        self.next_step = (step + 1) % STEPS;
        if self.next_step == 0 {
            self.next_bar = match self.song_loop {
                // Repeating a section: go back to its start at its end (or at the end of the song).
                Some((from, to)) if bar + 1 >= to.min(song_bars) => from.min(song_bars - 1),
                _ => (bar + 1) % song_bars,
            };
            self.loop_bar = (self.loop_bar + 1) % loop_bars;
        }
    }

    fn update_coefs(&mut self) {
        let sr = self.sample_rate as f32;
        for (coefs, track) in self.coefs.iter_mut().zip(&self.snapshot.tracks) {
            let p = track.synth;
            // Squared knobs give fine control over short times.
            let attack_seconds = 0.002 + p.attack * p.attack * 1.0;
            let release_seconds = 0.02 + p.release * p.release * 1.5;
            let glide_seconds = 0.01 + p.glide * p.glide * 0.4;
            // The filter closes faster on pluckier sounds.
            let bite_seconds = if p.bite_time > 0.0 { 0.03 + p.bite_time * p.bite_time * 1.5 } else { 0.35 - 0.3 * p.pluck };
            *coefs = SynthCoefs {
                attack_step: 1.0 / (attack_seconds * sr),
                release_factor: SILENCE.powf(1.0 / (release_seconds * sr)),
                // Three waves are louder than one, and a ringing filter is louder
                // than a flat one, so thick and squelchy sounds are turned down a little.
                gain: 0.25 * track.volume * track.volume / (1.0 + p.thickness) * (1.0 - 0.35 * p.resonance),
                thick: p.thickness * 0.8,
                detune: 2f32.powf(p.thickness * 18.0 / 1200.0), // up to 18 cents each way
                sustain: 1.0 - p.pluck,
                // Fast plucks settle in about 60 ms, gentle ones take over a second.
                body_factor: (-1.0 / ((1.2 - 1.14 * p.pluck) * sr)).exp(),
                // Brightness sweeps the low-pass filter from 100 Hz to about 14.7 kHz.
                cutoff: 100.0 * 2f32.powf(p.brightness * 7.2),
                damping: 1.1 - p.resonance,
                bite_octaves: p.bite * 5.0,
                bite_factor: (-(CONTROL_FRAMES as f32) / (bite_seconds * sr)).exp(),
                // Pluck shortens the ring: from a long sustain to a muted thud.
                string_keep: 0.998 - 0.02 * p.pluck,
                sub: p.sub * 1.6,
                noise: p.noise * 0.7,
                glide: p.glide > 0.0,
                glide_rate: 1.0 - (-1.0 / (glide_seconds * sr)).exp(),
            };
        }
        for (coefs, track) in self.fx.iter_mut().zip(&self.snapshot.tracks) {
            *coefs = FxCoefs::of(&track.fx, track.pan);
        }
    }

    /// Works out, for the coming block, what wobbles and sweeps do to each track.
    fn movement(&mut self, frames: usize) {
        // Where in the song the block starts, in bars. Sweeps only run in the song.
        let song_bar = (self.playing && self.mode == Mode::Song).then(|| {
            if self.frames_until_step <= 0.0 || self.playhead_bar < 0 {
                // A step is about to start right at the top of this block.
                self.coming_bar() as f32 + self.next_step as f32 / STEPS as f32
            } else {
                self.playhead_bar as f32 + (self.playhead as f32 + self.step_progress()) / STEPS as f32
            }
        });
        for i in 0..MAX_TRACKS {
            self.prev_gain[i] = self.move_gain[i];
            let track = &self.snapshot.tracks[i];
            let wobbling = track.wobble.target != WobbleTarget::Off && track.wobble.depth > 0.0;
            if i >= self.snapshot.track_count || !(wobbling || track.sweep_count > 0) {
                self.move_gain[i] = 1.0;
                continue;
            }
            let (mut fx, mut pan, mut gain) = (track.fx, track.pan, 1.0f32);
            if let Some(bar) = song_bar {
                for sweep in &track.sweeps[..track.sweep_count] {
                    if bar < sweep.from_bar as f32 || bar >= sweep.until_bar as f32 {
                        continue;
                    }
                    let along = (bar - sweep.from_bar as f32) / (sweep.until_bar - sweep.from_bar) as f32;
                    let value = sweep.from + (sweep.to - sweep.from) * along;
                    match sweep.what {
                        // Squared, like the volume slider, so it feels even to the ear.
                        SweepTarget::Volume => gain = value * value,
                        SweepTarget::Pan => pan = value,
                        SweepTarget::Drive => fx.drive = value,
                        SweepTarget::Echo => fx.echo = value,
                        SweepTarget::Reverb => fx.reverb = value,
                        SweepTarget::Crush => fx.crush = value,
                        SweepTarget::LowCut => fx.low_cut = value,
                        SweepTarget::HighCut => fx.high_cut = value,
                        SweepTarget::Bass => fx.bass = value,
                        SweepTarget::Treble => fx.treble = value,
                        SweepTarget::Chorus => fx.chorus = value,
                        SweepTarget::Mid => fx.mid = value,
                        SweepTarget::Flanger => fx.flanger = value,
                        SweepTarget::Phaser => fx.phaser = value,
                        SweepTarget::Width => fx.width = value,
                    }
                }
            }
            if wobbling {
                let phase = (self.clock / track.wobble.steps.max(1) as f64).fract() as f32;
                // 0 at the start of each cycle (untouched), up to 1 (moved all the way).
                let moved = match track.wobble.shape {
                    WobbleShape::Smooth => 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos(),
                    WobbleShape::Ramp => phase,
                    WobbleShape::Chop => (phase >= 0.5) as u8 as f32,
                };
                let depth = track.wobble.depth;
                match track.wobble.target {
                    WobbleTarget::Off => {}
                    WobbleTarget::Volume => gain *= 1.0 - depth * moved,
                    WobbleTarget::Pan => pan = (pan + depth * (2.0 * moved - 1.0)).clamp(-1.0, 1.0),
                    WobbleTarget::Filter => fx.high_cut = (fx.high_cut + depth * 0.9 * moved).min(1.0),
                }
            }
            self.fx[i] = FxCoefs::of(&fx, pan);
            self.move_gain[i] = gain;
        }
        if std::mem::take(&mut self.snap_gain) {
            self.prev_gain = self.move_gain;
        }
        self.clock += frames as f64 / Self::frames_per_step(self.sample_rate, self.snapshot.bpm);
    }

    /// Fills `out` with interleaved stereo frames.
    pub fn render(&mut self, out: &mut [f32]) {
        self.update_coefs();
        for block in out.chunks_mut(BLOCK * 2) {
            self.render_block(block);
        }
    }

    fn render_block(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        self.movement(frames);
        self.run_externals(frames);
        for i in 0..MAX_TRACKS {
            let id = self.snapshot.tracks[i].effect;
            let found = (id != 0 && i < self.snapshot.track_count)
                .then(|| self.effects.iter().position(|e| matches!(e, Some((other, _)) if *other == id)))
                .flatten();
            self.effect_for[i] = found.unwrap_or(NO_EXTERNAL);
        }

        // First pass: play every track's sound for this block into its own channel.
        let sr = self.sample_rate as f32;
        let mix = self.snapshot.mix;
        let triplet = if mix.echo_triplet { 2.0 / 3.0 } else { 1.0 };
        let echo_delay =
            (Self::frames_per_step(self.sample_rate, self.snapshot.bpm) * mix.echo_steps as f64 * triplet).round() as usize;
        self.echo.set_tone(mix.echo_tone);
        self.reverb.set_size(mix.reverb_size);
        self.reverb.set_tone(mix.reverb_tone);
        self.reverb.set_gap(mix.reverb_gap);
        // The middle setting swells back in the usual time; the ends are four times slower or faster.
        let pump_seconds = PUMP_SECONDS * 4f32.powf(1.0 - 2.0 * mix.pump_speed);
        self.duck_release = (-1.0 / (pump_seconds * sr)).exp();
        for k in 0..frames {
            if self.playing {
                if self.frames_until_step <= 0.0 {
                    let frames = self.step_frames(self.next_step);
                    self.fire_step(frames);
                    self.frames_until_step += frames;
                }
                self.frames_until_step -= 1.0;

                if self.rolling {
                    self.rolling = false;
                    for i in 0..MAX_TRACKS {
                        let mut roll = self.rolls[i];
                        if roll.remaining == 0 {
                            continue;
                        }
                        roll.countdown -= 1.0;
                        if roll.countdown <= 0.0 {
                            self.hit(i, roll.sound, roll.gain);
                            roll.remaining -= 1;
                            roll.countdown += roll.interval;
                        }
                        self.rolling |= roll.remaining > 0;
                        self.rolls[i] = roll;
                    }
                }
            }

            self.duck_target *= self.duck_release;
            if self.duck_target < 1.0e-6 {
                self.duck_target = 0.0;
            }
            self.duck += (self.duck_target - self.duck) * self.duck_attack;

            // One mixer channel per track, plus one for previews.
            let mut channels = [0.0f32; MAX_TRACKS + 1];
            for voice in self.drums.iter_mut().filter(|v| v.active) {
                if voice.wait > 0 {
                    voice.wait -= 1;
                    continue;
                }
                if voice.fade < 1.0 {
                    voice.gain *= voice.fade;
                    if voice.gain < 1.0e-4 {
                        voice.active = false;
                        continue;
                    }
                }
                let buffer = self.bank.get(voice.sound);
                let at = voice.pos as usize;
                if at >= buffer.len() {
                    voice.active = false;
                    continue;
                }
                // Between two stored points when the sound is tuned up or down.
                let next = buffer.get(at + 1).copied().unwrap_or(0.0);
                let sample = buffer[at] + (next - buffer[at]) * (voice.pos - at as f64) as f32;
                // The volume slider is squared so it feels even to the ear, and read
                // live so a change is heard on hits that are already ringing.
                let volume = match self.snapshot.tracks.get(voice.track) {
                    Some(track) => track.volume * track.volume,
                    None => 1.0,
                };
                channels[voice.track] += sample * voice.gain * volume;
                voice.pos += voice.rate;
            }

            for (slot, voice) in self.synths.iter_mut().enumerate().filter(|(_, v)| v.active) {
                let c = self.coefs[voice.track];
                if voice.gate > 0.0 {
                    voice.gate -= 1.0;
                    voice.env = (voice.env + c.attack_step).min(1.0);
                    voice.body = c.sustain + (voice.body - c.sustain) * c.body_factor;
                } else {
                    voice.env *= c.release_factor;
                    if voice.env < SILENCE {
                        voice.active = false;
                        continue;
                    }
                }
                voice.age = voice.age.saturating_add(1);

                if c.glide {
                    voice.step += (voice.target_step - voice.step) * c.glide_rate;
                }
                let wave = self.snapshot.tracks[voice.track].synth.wave;
                let mut raw = match wave {
                    Wave::Noise => {
                        self.noise ^= self.noise << 13;
                        self.noise ^= self.noise >> 17;
                        self.noise ^= self.noise << 5;
                        (self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0
                    }
                    Wave::String => {
                        // Each trip along the string averages neighbouring points,
                        // which dulls and quietens it the way a real string does.
                        let string = &mut self.strings[slot];
                        let len = voice.string_len;
                        let pos = voice.string_pos % len;
                        let next = (pos + 1) % len;
                        let out = string[pos];
                        string[pos] = (out + string[next]) * 0.5 * c.string_keep;
                        voice.string_pos = next;
                        out
                    }
                    Wave::Cowbell => {
                        // A second square a clashing interval above the first.
                        let square = |phase: f32| if phase < 0.5 { 1.0 } else { -1.0 };
                        let both = (square(voice.phase) + square(voice.phase_up)) * 0.5;
                        voice.phase_up = (voice.phase_up + voice.step * 1.48).fract();
                        both
                    }
                    _ => oscillator(wave, voice.phase, voice.step, voice.bite),
                };
                voice.phase = (voice.phase + voice.step).fract();
                if c.noise > 0.0 {
                    self.noise ^= self.noise << 13;
                    self.noise ^= self.noise >> 17;
                    self.noise ^= self.noise << 5;
                    raw += c.noise * ((self.noise as f32 / u32::MAX as f32) * 2.0 - 1.0);
                }
                if c.thick > 0.0 && !matches!(wave, Wave::Noise | Wave::Cowbell | Wave::String) {
                    let (up, down) = (voice.step * c.detune, voice.step / c.detune);
                    raw += c.thick
                        * (oscillator(wave, voice.phase_up, up, voice.bite)
                            + oscillator(wave, voice.phase_down, down, voice.bite));
                    voice.phase_up = (voice.phase_up + up).fract();
                    voice.phase_down = (voice.phase_down + down).fract();
                }

                // Re-tune the filter: Bite opens it at the start of a note
                // (further for harder notes), then lets it fall back.
                if voice.control == 0 {
                    let octaves = c.bite_octaves * voice.bite * (0.4 + 0.6 * voice.velocity);
                    let cutoff = (c.cutoff * 2f32.powf(octaves)).min(sr * 0.45);
                    let g = (PI * cutoff / sr).tan();
                    voice.a1 = 1.0 / (1.0 + g * (g + c.damping));
                    voice.a2 = g * voice.a1;
                    voice.a3 = g * voice.a2;
                    voice.bite *= c.bite_factor;
                }
                voice.control = (voice.control + 1) % CONTROL_FRAMES;

                // Low-pass filter (state-variable, stable at any setting).
                let v3 = raw - voice.ic2;
                let v1 = voice.a1 * voice.ic1 + voice.a2 * v3;
                let v2 = voice.ic2 + voice.a2 * voice.ic1 + voice.a3 * v3;
                voice.ic1 = 2.0 * v1 - voice.ic1;
                voice.ic2 = 2.0 * v2 - voice.ic2;

                // The deep layer skips the filter, so it stays full however dull the sound is set.
                let mut out = v2;
                if c.sub > 0.0 {
                    voice.sub_phase = (voice.sub_phase + voice.step * 0.5).fract();
                    out += c.sub * (voice.sub_phase * std::f32::consts::TAU).sin();
                }
                channels[voice.track] += out * voice.env * voice.body * voice.level * c.gain;
            }

            // The built-in sounds sit in the centre; outside instruments bring their own stereo.
            for i in 0..=MAX_TRACKS {
                let (mut left, mut right) = (channels[i], channels[i]);
                let slot = if i < MAX_TRACKS { self.external_for[i] } else { NO_EXTERNAL };
                if slot != NO_EXTERNAL {
                    let volume = self.snapshot.tracks[i].volume;
                    left += self.external_left[slot][k] * volume * volume;
                    right += self.external_right[slot][k] * volume * volume;
                }
                self.mix_left[i][k] = left;
                self.mix_right[i][k] = right;
            }
            self.duck_block[k] = self.duck;
        }

        // Second pass: each track's own effects, a block at a time. Crunch
        // comes first, then the track's effect plugin if it has one.
        for i in 0..MAX_TRACKS {
            let fx = self.fx[i];
            if fx.driven {
                for sample in self.mix_left[i][..frames].iter_mut().chain(self.mix_right[i][..frames].iter_mut()) {
                    *sample = (*sample * fx.drive_in).tanh() * fx.drive_out;
                }
            }
            if fx.shaped {
                self.shapers[i].process(&fx.shape, &mut self.mix_left[i][..frames], &mut self.mix_right[i][..frames]);
            }
            let slot = self.effect_for[i];
            if slot != NO_EXTERNAL {
                if let Some((_, effect)) = self.effects[slot].as_mut() {
                    let amount = self.snapshot.tracks[i].effect_amount;
                    if amount >= 1.0 {
                        effect.process(&mut self.mix_left[i][..frames], &mut self.mix_right[i][..frames]);
                    } else {
                        // Keep the sound as it went in, to blend with what comes out.
                        self.plain_left[..frames].copy_from_slice(&self.mix_left[i][..frames]);
                        self.plain_right[..frames].copy_from_slice(&self.mix_right[i][..frames]);
                        effect.process(&mut self.mix_left[i][..frames], &mut self.mix_right[i][..frames]);
                        for k in 0..frames {
                            self.mix_left[i][k] = self.plain_left[k] + (self.mix_left[i][k] - self.plain_left[k]) * amount;
                            self.mix_right[i][k] = self.plain_right[k] + (self.mix_right[i][k] - self.plain_right[k]) * amount;
                        }
                    }
                }
            }
        }

        // Third pass: pump, then share each track out between the straight
        // mix, the echo and the reverb, and add it all up.
        for (k, frame) in out.chunks_exact_mut(2).enumerate() {
            let (mut dry_left, mut dry_right) = (self.mix_left[DRY][k], self.mix_right[DRY][k]);
            let mut to_echo = 0.0f32;
            let mut to_reverb = 0.0f32;
            for i in 0..MAX_TRACKS {
                let fx = &self.fx[i];
                // Sweeps and volume wobbles glide across the block rather than stepping.
                let moved = self.prev_gain[i] + (self.move_gain[i] - self.prev_gain[i]) * (k as f32 / frames as f32);
                let dip = (1.0 - fx.pump * self.duck_block[k]) * moved;
                let left = self.mix_left[i][k] * dip * fx.pan_left;
                let right = self.mix_right[i][k] * dip * fx.pan_right;
                self.levels[i] += (left * left + right * right) as f64;
                dry_left += left;
                dry_right += right;
                let centre = (left + right) * 0.5;
                to_echo += centre * fx.echo;
                to_reverb += centre * fx.reverb;
            }
            self.level_frames += 1;
            let (echo_left, echo_right) = self.echo.process(to_echo, echo_delay, mix.echo_feedback);
            let (reverb_left, reverb_right) = self.reverb.process(to_reverb);

            // Soft clip: loud mixes get squashed gently instead of crackling.
            frame[0] = ((dry_left + echo_left + reverb_left) * 0.7).tanh();
            frame[1] = ((dry_right + echo_right + reverb_right) * 0.7).tanh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Command, Fx, Sound};

    const SR: f32 = 44_100.0;

    fn sequencer(project: &Project) -> Sequencer {
        Sequencer::new(Arc::new(SoundBank::new(SR)), SR, Box::new(Snapshot::from(project)))
    }

    fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    fn render(seq: &mut Sequencer, frames: usize) -> Vec<f32> {
        let mut buf = vec![0.0; 2 * frames];
        seq.render(&mut buf);
        buf
    }

    /// A project with one synth track holding one note.
    fn one_note(pitch: u8, start: usize, length: usize, synth: SynthParams) -> Project {
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::AddNote { track, pattern: 0, pitch, start, length }).unwrap();
        p.apply(Command::SetSynth { track, synth }).unwrap();
        p
    }

    #[test]
    fn silent_until_play_then_audible() {
        let mut seq = sequencer(&Project::starter());
        assert_eq!(peak(&render(&mut seq, 4410)), 0.0);
        assert_eq!(seq.playhead(), -1);

        seq.play(Mode::Loop(0));
        let buf = render(&mut seq, 4410);
        assert!(peak(&buf) > 0.2);
        assert!(peak(&buf) <= 1.0);
        assert_eq!(seq.playhead(), 0);
    }

    #[test]
    fn steps_land_on_the_tempo_grid() {
        // One kick on step 4 only: nothing before it, sound right at it.
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
        let id = p.tracks[0].id;
        p.apply(Command::SetStep { track: id, pattern: 0, step: 4, on: true }).unwrap();
        let mut seq = sequencer(&p);
        seq.play(Mode::Loop(0));

        let step = Sequencer::frames_per_step(SR as f64, 120.0); // 5512.5
        let before = (step * 4.0).floor() as usize;
        assert_eq!(peak(&render(&mut seq, before)), 0.0);
        assert!(peak(&render(&mut seq, 200)) > 0.1);
        assert_eq!(seq.playhead(), 4);
    }

    #[test]
    fn song_mode_follows_the_grid_and_loops() {
        // Kick on step 0 of pattern B only. Song: bar 0 silent, bar 1 plays B, bar 2 plays A (empty).
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::SetStep { track, pattern: 1, step: 0, on: true }).unwrap();
        p.apply(Command::SetCell { track, bar: 1, pattern: Some(1) }).unwrap();
        p.apply(Command::SetCell { track, bar: 2, pattern: Some(0) }).unwrap();
        let mut seq = sequencer(&p);
        seq.play(Mode::Song);

        let bar = 88_200; // 16 steps at 120 BPM is exactly two seconds
        assert_eq!(peak(&render(&mut seq, bar)), 0.0, "bar 0 is silent");
        assert_eq!(seq.playhead_bar(), 0);
        assert!(peak(&render(&mut seq, bar)) > 0.1, "bar 1 plays pattern B");
        assert_eq!(seq.playhead_bar(), 1);
        assert_eq!(peak(&render(&mut seq, bar)), 0.0, "bar 2 plays the empty pattern A");
        assert_eq!(seq.playhead_bar(), 2);
        // The song is three bars long, so it starts over.
        assert_eq!(peak(&render(&mut seq, bar)), 0.0);
        assert_eq!(seq.playhead_bar(), 0);
        assert!(peak(&render(&mut seq, bar)) > 0.1);
    }

    #[test]
    fn looping_plays_the_chosen_pattern_and_can_switch() {
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::SetStep { track, pattern: 3, step: 0, on: true }).unwrap();
        let mut seq = sequencer(&p);

        seq.play(Mode::Loop(0));
        assert_eq!(peak(&render(&mut seq, 88_200)), 0.0);
        assert_eq!(seq.playhead_bar(), -1);
        seq.set_loop(3);
        assert!(peak(&render(&mut seq, 88_200)) > 0.1);
    }

    #[test]
    fn long_patterns_play_all_their_bars() {
        // A two-bar pattern with a clave on the first step of bar 1 and the third step of bar 2.
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Clave }).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::SetPatternBars { pattern: 0, bars: 2 }).unwrap();
        p.apply(Command::SetStep { track, pattern: 0, step: 0, on: true }).unwrap();
        p.apply(Command::SetStep { track, pattern: 0, step: 18, on: true }).unwrap();
        let step = Sequencer::frames_per_step(SR as f64, 120.0);
        let bar = 88_200;
        let expect = |found: Vec<usize>, wanted: &[f64], what: &str| {
            assert_eq!(found.len(), wanted.len(), "{what}: {found:?}");
            for (at, want) in found.iter().zip(wanted) {
                assert!((*at as f64 - want).abs() < 40.0, "{what}: hit at {at}, expected {want}");
            }
        };

        // On repeat: bar 1, bar 2, then round again. The playhead counts to 32.
        let mut seq = sequencer(&p);
        seq.play(Mode::Loop(0));
        let found = onsets(&mono(&render(&mut seq, bar * 3)), 300);
        expect(found, &[0.0, bar as f64 + 2.0 * step, 2.0 * bar as f64], "repeat");
        render(&mut seq, bar / 2);
        assert!((16..32).contains(&seq.playhead()), "playhead is in the second bar: {}", seq.playhead());

        // In the song, a run of A's walks through the bars; a lone A plays only bar 1.
        // Song: A A . A  ->  bar 1, bar 2, silence, bar 1 again.
        p.apply(Command::SetSongRow { track, bar: 0, patterns: "AA.A".into() }).unwrap();
        let mut seq = sequencer(&p);
        seq.play(Mode::Song);
        let found = onsets(&mono(&render(&mut seq, bar * 4)), 300);
        expect(found, &[0.0, bar as f64 + 2.0 * step, 3.0 * bar as f64], "song");

        // Three A's in a row wrap around: bar 1, bar 2, bar 1.
        p.apply(Command::SetSongRow { track, bar: 0, patterns: "AAA.".into() }).unwrap();
        let mut seq = sequencer(&p);
        seq.play(Mode::Song);
        let found = onsets(&mono(&render(&mut seq, bar * 3)), 300); // the song is three bars long
        expect(found, &[0.0, bar as f64 + 2.0 * step, 2.0 * bar as f64], "wrapping run");
    }

    /// A stand-in for a plugin: a steady signal (louder on the left) while
    /// any note is held, switching exactly on the frames it is told to.
    struct Beeper {
        log: Arc<std::sync::Mutex<Vec<(char, u8, usize)>>>,
        held: i32,
        /// (frame within the coming block, change in held notes)
        changes: Vec<(usize, i32)>,
        rendered: usize,
    }

    impl External for Beeper {
        fn note_on(&mut self, pitch: u8, _velocity: f32, offset: usize) {
            self.log.lock().unwrap().push(('+', pitch, self.rendered + offset));
            self.changes.push((offset, 1));
        }
        fn note_off(&mut self, pitch: u8, offset: usize) {
            self.log.lock().unwrap().push(('-', pitch, self.rendered + offset));
            self.changes.push((offset, -1));
        }
        fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
            for k in 0..left.len() {
                self.held += self.changes.iter().filter(|(at, _)| *at == k).map(|(_, d)| d).sum::<i32>();
                left[k] = if self.held > 0 { 0.5 } else { 0.0 };
                right[k] = if self.held > 0 { 0.25 } else { 0.0 };
            }
            self.changes.clear();
            self.rendered += left.len();
        }
    }

    /// A sequencer whose only track is played by a [`Beeper`], and the beeper's log.
    fn with_beeper(notes: &[(u8, usize, usize, f32)], fx: Fx) -> (Sequencer, Arc<std::sync::Mutex<Vec<(char, u8, usize)>>>) {
        let mut p = phrase(SynthParams::default(), notes);
        let track = p.tracks[0].id;
        p.apply(Command::SetFx { track, fx }).unwrap();
        p.apply(Command::SetVolume { track, volume: 1.0 }).unwrap();
        let mut snapshot = Box::new(Snapshot::from(&p));
        snapshot.tracks[0].kind = Kind::Plugin;
        snapshot.tracks[0].external = track;
        let mut seq = Sequencer::new(Arc::new(SoundBank::new(SR)), SR, snapshot);
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let beeper = Beeper { log: log.clone(), held: 0, changes: Vec::new(), rendered: 0 };
        assert!(seq.set_external(track, Some(Box::new(beeper))).is_none());
        (seq, log)
    }

    #[test]
    fn outside_instruments_get_their_notes_on_the_exact_frame() {
        // A2 on step 2 for two steps, then E3 on step 9 for one.
        let (mut seq, log) = with_beeper(&[(45, 2, 2, 0.8), (52, 9, 1, 0.8)], Fx::default());
        let step = Sequencer::frames_per_step(SR as f64, 120.0); // 5512.5 frames
        seq.play(Mode::Loop(0));
        // Render in awkward chunk sizes, as a sound card might.
        let mut buf = Vec::new();
        for size in [100, 517, 1024, 3, 4096].iter().cycle().take(60) {
            buf.extend(render(&mut seq, *size));
        }
        let (left, right): (Vec<f32>, Vec<f32>) = buf.chunks(2).map(|f| (f[0], f[1])).unzip();

        let events = log.lock().unwrap().clone();
        let on = |pitch: u8| events.iter().find(|e| e.0 == '+' && e.1 == pitch).unwrap().2;
        let off = |pitch: u8| events.iter().find(|e| e.0 == '-' && e.1 == pitch).unwrap().2;
        assert_eq!(on(45), (step * 2.0).ceil() as usize);
        assert_eq!(on(52), (step * 9.0).ceil() as usize);
        // Notes are let go at 95% of their length.
        assert!((off(45) as f64 - (step * 2.0 + step * 2.0 * 0.95)).abs() <= 1.0, "off at {}", off(45));
        assert!(off(52) < (step * 10.0) as usize);

        // The sound in the mix switches on and off on those same frames, in stereo.
        assert_eq!(left[on(45) - 1], 0.0);
        assert!(left[on(45)] > 0.3 && right[on(45)] > 0.1 && left[on(45)] > right[on(45)] * 1.5);
        assert!(left[off(45) - 1] > 0.3);
        assert_eq!(left[off(45)], 0.0);
        assert_eq!(left[on(52) - 1], 0.0);
        assert!(left[on(52)] > 0.3);
    }

    #[test]
    fn outside_instruments_follow_stop_volume_effects_and_removal() {
        let step = Sequencer::frames_per_step(SR as f64, 120.0) as usize;
        let (mut seq, log) = with_beeper(&[(45, 0, 16, 0.8)], Fx::default());
        seq.play(Mode::Loop(0));
        let playing = render(&mut seq, step * 2);
        assert!(peak(&playing) > 0.3);

        // Stop lets go of the held note straight away.
        seq.stop();
        render(&mut seq, 600);
        assert_eq!(log.lock().unwrap().iter().filter(|e| e.0 == '-').count(), 1);
        assert_eq!(peak(&render(&mut seq, 2000)), 0.0);

        // Crunch and Space work on it like on any other track.
        let (mut plain, _) = with_beeper(&[(45, 0, 16, 0.8)], Fx::default());
        let (mut wet, _) = with_beeper(&[(45, 0, 4, 0.8)], Fx { drive: 1.0, reverb: 1.0, ..Fx::default() });
        plain.play(Mode::Loop(0));
        wet.play(Mode::Loop(0));
        assert!(energy(&render(&mut wet, step * 2)) > energy(&render(&mut plain, step * 2)) * 1.2);
        render(&mut wet, step * 3);
        assert!(energy(&render(&mut wet, step)) > 0.001, "the reverb tail rings after the note ended");

        // Taking the instrument away silences the track and hands the instrument back.
        let (mut seq, _) = with_beeper(&[(45, 0, 16, 0.8)], Fx::default());
        seq.play(Mode::Loop(0));
        render(&mut seq, step);
        let id = seq.snapshot.tracks[0].external;
        assert!(seq.set_external(id, None).is_some());
        assert_eq!(peak(&render(&mut seq, step)), 0.0);
        assert!(seq.set_external(id, None).is_none());
    }

    /// A stand-in for an effect plugin: swaps left and right, halves the
    /// level, and counts how much it was given.
    struct Swapper {
        frames: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ExternalEffect for Swapper {
        fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
            self.frames.fetch_add(left.len(), std::sync::atomic::Ordering::Relaxed);
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                (*l, *r) = (*r * 0.5, *l * 0.5);
            }
        }
    }

    #[test]
    fn a_tracks_sound_passes_through_its_outside_effect() {
        let step = Sequencer::frames_per_step(SR as f64, 120.0) as usize;
        // The Beeper plays 0.5 on the left and 0.25 on the right while its note is held.
        let (mut plain, _) = with_beeper(&[(45, 0, 16, 0.8)], Fx::default());
        let (mut seq, _) = with_beeper(&[(45, 0, 16, 0.8)], Fx::default());
        let id = seq.snapshot.tracks[0].external;
        seq.snapshot.tracks[0].effect = id;
        let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        assert!(seq.set_effect(id, Some(Box::new(Swapper { frames: frames.clone() }))).is_none());

        plain.play(Mode::Loop(0));
        seq.play(Mode::Loop(0));
        let mut dry = Vec::new();
        let mut wet = Vec::new();
        for size in [100, 517, 1024, 3] {
            dry.extend(render(&mut plain, size));
            wet.extend(render(&mut seq, size));
        }
        assert_eq!(frames.load(std::sync::atomic::Ordering::Relaxed), 100 + 517 + 1024 + 3, "it sees every frame once");
        // Before the mix's soft clip: dry is (0.5, 0.25), so swapped and halved is (0.125, 0.25).
        let clip = |x: f32| (x * 0.7).tanh();
        let (d, w) = (&dry[2000..2002], &wet[2000..2002]);
        assert!((d[0] - clip(0.5)).abs() < 1e-6 && (d[1] - clip(0.25)).abs() < 1e-6);
        assert!((w[0] - clip(0.125)).abs() < 1e-6 && (w[1] - clip(0.25)).abs() < 1e-6, "{w:?}");

        // Taking the effect away brings the plain sound back; other tracks are never touched.
        assert!(seq.set_effect(id, None).is_some());
        let back = render(&mut seq, step);
        assert!((back[2000] - clip(0.5)).abs() < 1e-6);

        // An effect on a drum track works the same way.
        let mut p = kick_with(Fx::default());
        let track = p.tracks[0].id;
        p.apply(Command::SetVolume { track, volume: 1.0 }).unwrap();
        let mut normal = sequencer(&p);
        let mut halved = sequencer(&p);
        halved.snapshot.tracks[0].effect = track;
        halved.set_effect(track, Some(Box::new(Swapper { frames })));
        normal.play(Mode::Loop(0));
        halved.play(Mode::Loop(0));
        let (a, b) = (render(&mut normal, 4000), render(&mut halved, 4000));
        assert!(energy(&b) < energy(&a) * 0.5 && energy(&b) > 0.0);
    }

    /// One held note filling a one-bar pattern, laid out over the first three bars of the song.
    fn drone(wave: Wave) -> Project {
        let synth = SynthParams { wave, brightness: 1.0, attack: 0.0, release: 0.05, ..SynthParams::default() };
        let mut p = one_note(60, 0, 16, synth);
        let track = p.tracks[0].id;
        p.apply(Command::SetSongRow { track, bar: 0, patterns: "AAA".into() }).unwrap();
        p
    }

    /// Energy on the left and on the right in `frames` frames starting at frame `from`.
    fn sides(buf: &[f32], from: usize, frames: usize) -> (f32, f32) {
        let part = &buf[from * 2..(from + frames) * 2];
        (part.chunks(2).map(|f| f[0] * f[0]).sum(), part.chunks(2).map(|f| f[1] * f[1]).sum())
    }

    #[test]
    fn wobble_moves_volume_pan_and_brightness_in_time() {
        // At 120 BPM a step is 5512.5 frames.
        let step = 5512;
        let play = |wave: Wave, wobble: Wobble| {
            let mut p = drone(wave);
            let track = p.tracks[0].id;
            p.apply(Command::SetWobble { track, wobble }).unwrap();
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            render(&mut s, 16 * step)
        };
        let still = play(Wave::Sine, Wobble::default());
        let full = sides(&still, step, step).0;
        assert!(full > 1.0);

        // Chop over 8 steps: four steps of sound, four of silence.
        let chop = play(Wave::Sine, Wobble { target: WobbleTarget::Volume, steps: 8, depth: 1.0, shape: WobbleShape::Chop });
        assert!((sides(&chop, step, step).0 / full - 1.0).abs() < 0.01);
        assert!(sides(&chop, 5 * step, 2 * step).0 < full * 1e-6);
        assert!((sides(&chop, 9 * step, step).0 / full - 1.0).abs() < 0.01, "and back again");
        // Half depth only turns it down part of the way.
        let half = play(Wave::Sine, Wobble { target: WobbleTarget::Volume, steps: 8, depth: 0.5, shape: WobbleShape::Chop });
        let dipped = sides(&half, 5 * step, step).0 / full;
        assert!((dipped - 0.25).abs() < 0.02, "half the level is a quarter of the energy ({dipped})");

        // Side to side once a bar: left at the start, right in the middle.
        let pan = play(Wave::Sine, Wobble { target: WobbleTarget::Pan, steps: 16, depth: 1.0, shape: WobbleShape::Smooth });
        let (start, middle) = (sides(&pan, 0, step / 2), sides(&pan, 8 * step - step / 4, step / 2));
        assert!(start.1 < start.0 * 0.02, "{start:?}");
        assert!(middle.0 < middle.1 * 0.02, "{middle:?}");

        // The filter closes as each cycle goes on, taking the buzz off a bright sound.
        let dull = play(Wave::Saw, Wobble { target: WobbleTarget::Filter, steps: 16, depth: 1.0, shape: WobbleShape::Ramp });
        let bright = play(Wave::Saw, Wobble::default());
        let buzz = |buf: &[f32], from: usize| {
            let part = mono(&buf[from * 2..(from + step) * 2]);
            part.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>()
        };
        assert!((buzz(&dull, 0) / buzz(&bright, 0) - 1.0).abs() < 0.2, "open at the start of the cycle");
        assert!(buzz(&dull, 14 * step) < buzz(&bright, 14 * step) * 0.5, "closed near its end");
    }

    #[test]
    fn sweeps_slide_a_setting_during_part_of_the_song() {
        let bar = 88_200;
        let mut p = drone(Wave::Sine);
        let track = p.tracks[0].id;
        let fade = Sweep { what: SweepTarget::Volume, from_bar: 0, until_bar: 2, from: 0.0, to: 1.0 };
        let right = Sweep { what: SweepTarget::Pan, from_bar: 2, until_bar: 3, from: 1.0, to: 1.0 };
        p.apply(Command::SetSweeps { track, sweeps: vec![fade, right] }).unwrap();

        let mut s = sequencer(&p);
        s.play(Mode::Song);
        let buf = render(&mut s, 3 * bar);
        let window = 8000;
        assert!(peak(&buf[..2 * 256]) < 0.001, "a fade-in starts from silence, without a blip");
        let (early, half, late) = (sides(&buf, 2000, window).0, sides(&buf, bar, window).0, sides(&buf, 2 * bar - 20_000, window).0);
        assert!(early < half * 0.01 && half < late * 0.2, "{early} {half} {late}");
        // In the third bar the fade is over (full level) and the other sweep holds the sound on the right.
        let third = sides(&buf, 2 * bar + 4000, window);
        assert!(third.0 < third.1 * 0.001 && late > third.1 * 0.5 && late < third.1 * 0.75, "{third:?} {late}");

        // Repeating a pattern is not the song, so nothing slides.
        let mut s = sequencer(&p);
        s.play(Mode::Loop(0));
        let looped = render(&mut s, bar);
        let start = sides(&looped, 2000, window);
        assert!((start.0 / third.1 - 1.0).abs() < 0.15 && start.0 == start.1);

        // Starting part-way through picks the fade up where it would be.
        let mut s = sequencer(&p);
        s.play_from(Mode::Song, 1, None);
        let from_one = render(&mut s, window + 4000);
        assert!((sides(&from_one, 2000, window).0 / half - 1.0).abs() < 0.2);
    }

    #[test]
    fn pan_solo_tune_and_live_volume_work() {
        let left_right = |buf: &[f32]| {
            let (l, r): (Vec<f32>, Vec<f32>) = buf.chunks(2).map(|f| (f[0], f[1])).unzip();
            (energy(&l), energy(&r))
        };
        // Pan: fully left leaves the right side silent and the left side as it was.
        let mut p = kick_with(Fx::default());
        let track = p.tracks[0].id;
        let centre = { let mut s = sequencer(&p); s.play(Mode::Loop(0)); left_right(&render(&mut s, 8000)) };
        p.apply(Command::SetPan { track, pan: -1.0 }).unwrap();
        let left = { let mut s = sequencer(&p); s.play(Mode::Loop(0)); left_right(&render(&mut s, 8000)) };
        assert_eq!(left.1, 0.0);
        assert!((left.0 - centre.0).abs() < centre.0 * 0.001 && centre.0 == centre.1);
        p.apply(Command::SetPan { track, pan: 0.5 }).unwrap();
        let right = { let mut s = sequencer(&p); s.play(Mode::Loop(0)); left_right(&render(&mut s, 8000)) };
        assert!(right.0 < right.1 * 0.3 && right.0 > 0.0, "half right: quieter on the left ({right:?})");
        p.apply(Command::SetPan { track, pan: 0.0 }).unwrap();

        // Tune: an octave down, the kick takes twice as long to play.
        let length = |semitones: i8| {
            let mut p = p.clone();
            p.apply(Command::SetTune { track, semitones }).unwrap();
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            let buf = mono(&render(&mut s, 60_000));
            buf.iter().rposition(|x| x.abs() > 0.001).unwrap()
        };
        let (normal, low, high) = (length(0), length(-12), length(12));
        assert!((low as f32 / normal as f32 - 2.0).abs() < 0.1 && (high as f32 / normal as f32 - 0.5).abs() < 0.1, "{normal} {low} {high}");
        // On a synth track it moves the notes instead.
        let sine = SynthParams { wave: Wave::Sine, brightness: 1.0, attack: 0.0, release: 0.1, ..SynthParams::default() };
        let pitch = |semitones: i8| {
            let mut p = phrase(sine, &[(57, 0, 16, 0.8)]);
            let track = p.tracks[0].id;
            p.apply(Command::SetTune { track, semitones }).unwrap();
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            cycles(&mono(&render(&mut s, 22_050))) as f32
        };
        assert!((pitch(12) / pitch(0) - 2.0).abs() < 0.05);

        // Volume changes reach a hit that is already ringing.
        let mut s = sequencer(&p);
        s.play(Mode::Loop(0));
        assert!(peak(&render(&mut s, 2000)) > 0.1);
        p.apply(Command::SetVolume { track, volume: 0.0 }).unwrap();
        s.set_snapshot(Box::new(Snapshot::from(&p)));
        assert_eq!(peak(&render(&mut s, 2000)), 0.0);

        // Solo: with a second track soloed, the kick sits out; un-soloed, both play.
        let mut p = kick_with(Fx::default());
        p.apply(Command::AddTrack { sound: Sound::Clave }).unwrap();
        let (kick, clave) = (p.tracks[0].id, p.tracks[1].id);
        p.apply(Command::SetStep { track: clave, pattern: 0, step: 8, on: true }).unwrap();
        let hits = |p: &Project| { let mut s = sequencer(p); s.play(Mode::Loop(0)); onsets(&mono(&render(&mut s, 80_000)), 3000).len() };
        assert_eq!(hits(&p), 2);
        p.apply(Command::SetSolo { track: clave, solo: true }).unwrap();
        assert_eq!(hits(&p), 1);
        p.apply(Command::SetSolo { track: kick, solo: true }).unwrap();
        assert_eq!(hits(&p), 2, "two soloed tracks both play");
    }

    #[test]
    fn the_song_can_start_anywhere_and_repeat_a_section() {
        // A clave on the first step of pattern A; the song plays A only in bar 2 (the third bar).
        let mut p = claves("x...............", 0.0);
        let track = p.tracks[0].id;
        p.apply(Command::SetSongRow { track, bar: 0, patterns: "..A.A".into() }).unwrap();
        let bar = 88_200;
        let starts = |from: usize, repeat: Option<(usize, usize)>, bars: usize| {
            let mut s = sequencer(&p);
            s.play_from(Mode::Song, from, repeat);
            onsets(&mono(&render(&mut s, bar * bars)), 3000).iter().map(|at| (*at as f64 / bar as f64).round() as usize).collect::<Vec<_>>()
        };
        assert_eq!(starts(0, None, 5), [2, 4], "from the top: bars 2 and 4");
        assert_eq!(starts(2, None, 3), [0, 2], "from bar 2: at once, then bar 4");
        assert_eq!(starts(2, Some((2, 3)), 4), [0, 1, 2, 3], "repeating bar 2 alone");
        assert_eq!(starts(1, Some((1, 3)), 4), [1, 3], "repeating bars 1-2");
        assert_eq!(starts(4, Some((4, 99)), 3), [0, 1, 2], "a range past the end stops at the song's end");
        assert_eq!(starts(0, Some((3, 3)), 5), [2, 4], "an empty range is ignored");
    }

    #[test]
    fn track_levels_and_song_effect_settings() {
        // Levels: the track that plays reads above zero, the empty one reads zero.
        let mut p = kick_with(Fx::default());
        p.apply(Command::AddTrack { sound: Sound::Clave }).unwrap();
        let mut s = sequencer(&p);
        s.play(Mode::Loop(0));
        render(&mut s, 20_000);
        let (levels, frames) = s.take_levels();
        assert_eq!(frames, 20_000);
        assert!(levels[0] > 1.0e-4 && levels[1] == 0.0, "{levels:?}");
        assert_eq!(s.take_levels().1, 0, "taking them starts a fresh count");

        // Echo time: with the gap set to 2 steps the repeat is there by step 2; at 6 steps it is not.
        let step = Sequencer::frames_per_step(SR as f64, 120.0);
        let at_step_two = |echo_steps: u8| {
            let mut p = claves("x...............", 0.0);
            let track = p.tracks[0].id;
            p.apply(Command::SetFx { track, fx: Fx { echo: 1.0, ..Fx::default() } }).unwrap();
            p.apply(Command::SetMix { mix: crate::project::Mix { echo_steps, ..Default::default() } }).unwrap();
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            render(&mut s, (step * 2.0) as usize - 100);
            energy(&render(&mut s, 3000))
        };
        assert!(at_step_two(2) > 0.01 && at_step_two(6) < 1.0e-6, "{} {}", at_step_two(2), at_step_two(6));
    }

    #[test]
    fn a_tracks_tone_effects_reach_the_mix() {
        let play = |fx: Fx| {
            let mut s = sequencer(&kick_with(fx));
            s.play(Mode::Loop(0));
            render(&mut s, 20_000)
        };
        let plain = play(Fx::default());
        // A kick is nearly all low end: cutting the lows removes most of it, boosting the bass adds to it.
        assert!(energy(&play(Fx { low_cut: 0.8, ..Fx::default() })) < energy(&plain) * 0.05);
        assert!(energy(&play(Fx { bass: 1.0, ..Fx::default() })) > energy(&plain) * 1.5);
        assert!(energy(&play(Fx { high_cut: 1.0, ..Fx::default() })) < energy(&plain));
        // Chorus spreads it left and right; the others keep it centred.
        let wide = play(Fx { chorus: 1.0, ..Fx::default() });
        assert!(wide.chunks(2).any(|f| (f[0] - f[1]).abs() > 0.01));
        assert!(play(Fx { squash: 1.0, crush: 0.5, ..Fx::default() }).iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        // Only the track that has them is touched.
        let mut p = kick_with(Fx::default());
        p.apply(Command::AddTrack { sound: Sound::Clave }).unwrap();
        let clave = p.tracks[1].id;
        p.apply(Command::SetFx { track: clave, fx: Fx { low_cut: 1.0, crush: 1.0, ..Fx::default() } }).unwrap();
        let mut s = sequencer(&p);
        s.play(Mode::Loop(0));
        assert_eq!(render(&mut s, 20_000), plain);
    }

    #[test]
    fn muted_tracks_are_silent() {
        let mut p = Project::starter();
        for id in p.tracks.iter().map(|t| t.id).collect::<Vec<_>>() {
            p.apply(Command::SetMuted { track: id, muted: true }).unwrap();
        }
        let mut seq = sequencer(&p);
        seq.play(Mode::Loop(0));
        assert_eq!(peak(&render(&mut seq, 44_100)), 0.0);
    }

    #[test]
    fn voice_pools_never_overflow() {
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let mut seq = sequencer(&p);
        for i in 0..DRUM_VOICES * 3 {
            seq.trigger(Sound::HatOpen.index(), 1.0);
            seq.note_on(0, 40 + (i % 40) as u8, 1.0, 0.8);
        }
        seq.note_on(MAX_TRACKS + 5, 60, 1.0, 0.8); // out-of-range slot is ignored
        let buf = render(&mut seq, 4096);
        assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }

    #[test]
    fn synth_note_plays_at_the_right_pitch_and_time() {
        // A4 (440 Hz) starting on step 2, one step long.
        let synth = SynthParams { wave: Wave::Sine, brightness: 1.0, attack: 0.0, release: 0.0, ..SynthParams::default() };
        let mut seq = sequencer(&one_note(69, 2, 1, synth));
        seq.play(Mode::Loop(0));

        let step = Sequencer::frames_per_step(SR as f64, 120.0);
        assert_eq!(peak(&render(&mut seq, (step * 2.0).floor() as usize)), 0.0);

        // Count upward zero crossings over 0.1 s of the held note: 440 Hz gives 44.
        let buf = render(&mut seq, 4410);
        let mono: Vec<f32> = buf.chunks(2).map(|f| f[0]).collect();
        let crossings = mono.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((43..=45).contains(&crossings), "counted {crossings} cycles");

        // One step is 125 ms and release is at its shortest, so half a second on it is gone.
        render(&mut seq, 22_050);
        assert_eq!(peak(&render(&mut seq, 4410)), 0.0);
    }

    #[test]
    fn brightness_removes_high_frequencies() {
        let roughness = |brightness: f32| {
            let synth = SynthParams { wave: Wave::Saw, brightness, attack: 0.0, release: 0.2, ..SynthParams::default() };
            let mut seq = sequencer(&one_note(45, 0, 8, synth));
            seq.play(Mode::Loop(0));
            let buf = render(&mut seq, 22_050);
            // Energy of the jumps between neighbouring samples: big for buzzy sounds.
            let mono: Vec<f32> = buf.chunks(2).map(|f| f[0]).collect();
            mono.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>()
        };
        assert!(roughness(1.0) > roughness(0.1) * 3.0);
    }

    /// One kick on step 0 of pattern A, with the given effects.
    fn kick_with(fx: Fx) -> Project {
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::SetStep { track, pattern: 0, step: 0, on: true }).unwrap();
        p.apply(Command::SetFx { track, fx }).unwrap();
        p
    }

    fn energy(buf: &[f32]) -> f32 {
        buf.iter().map(|s| s * s).sum()
    }

    #[test]
    fn without_effects_the_mix_is_centred_and_ends_cleanly() {
        let mut seq = sequencer(&kick_with(Fx::default()));
        seq.play(Mode::Loop(0));
        let buf = render(&mut seq, 40_000);
        assert!(buf.chunks(2).all(|f| f[0] == f[1]), "left and right are identical");
        seq.stop();
        render(&mut seq, 30_000);
        assert_eq!(peak(&render(&mut seq, 4410)), 0.0);
    }

    #[test]
    fn echo_repeats_the_hit_three_steps_later() {
        let step = Sequencer::frames_per_step(SR as f64, 120.0);
        // Listen to step 3 only. The plain kick is nearly over by then; with
        // echo, its loud start comes round again exactly there.
        let window = |fx: Fx| {
            let mut seq = sequencer(&kick_with(fx));
            seq.play(Mode::Loop(0));
            let before = energy(&render(&mut seq, (step * 3.0) as usize - 50)[(step * 2.0) as usize * 2..]);
            (before, energy(&render(&mut seq, step as usize)))
        };
        let (dry_before, dry) = window(Fx::default());
        let (wet_before, wet) = window(Fx { echo: 1.0, ..Fx::default() });
        assert_eq!(dry_before, wet_before, "nothing changes before the first repeat");
        assert!(wet > dry * 20.0 && wet > 5.0, "the repeat is loud (dry {dry}, wet {wet})");
    }

    #[test]
    fn reverb_adds_a_wide_tail() {
        let mut seq = sequencer(&kick_with(Fx { reverb: 1.0, ..Fx::default() }));
        seq.play(Mode::Loop(0));
        render(&mut seq, 30_000); // past the end of the kick itself
        let tail = render(&mut seq, 20_000);
        assert!(energy(&tail) > 0.01);
        assert!(tail.chunks(2).any(|f| (f[0] - f[1]).abs() > 0.001), "left and right differ");
        assert!(tail.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn crunch_makes_a_quiet_track_louder_and_grittier() {
        let loudness = |drive: f32| {
            let mut p = kick_with(Fx { drive, ..Fx::default() });
            let track = p.tracks[0].id;
            p.apply(Command::SetVolume { track, volume: 0.4 }).unwrap();
            let mut seq = sequencer(&p);
            seq.play(Mode::Loop(0));
            let buf = render(&mut seq, 20_000);
            assert!(peak(&buf) <= 1.0);
            energy(&buf)
        };
        assert!(loudness(1.0) > loudness(0.0) * 4.0);
    }

    #[test]
    fn thickness_pluck_and_octave_shape_the_synth() {
        let base = SynthParams { wave: Wave::Saw, brightness: 1.0, attack: 0.0, release: 0.1, ..SynthParams::default() };
        let play = |synth: SynthParams, frames: usize| {
            let mut seq = sequencer(&one_note(57, 0, 16, synth));
            seq.play(Mode::Loop(0));
            render(&mut seq, frames).chunks(2).map(|f| f[0]).collect::<Vec<f32>>()
        };
        let cycles = |mono: &[f32]| mono.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f32;

        // Octave: one octave up doubles the number of cycles.
        let sine = SynthParams { wave: Wave::Sine, ..base };
        let ratio = cycles(&play(SynthParams { octave: 1, ..sine }, 22_050)) / cycles(&play(sine, 22_050));
        assert!((ratio - 2.0).abs() < 0.05, "ratio {ratio}");

        // Pluck: a held note has faded a lot after half a second.
        let late = |synth: SynthParams| energy(&play(synth, 44_100)[22_050..]);
        assert!(late(SynthParams { pluck: 1.0, ..base }) < late(base) * 0.01);

        // Thickness: detuned copies drift against each other, so the level wobbles over time.
        let wobble = |synth: SynthParams| {
            let mono = play(synth, 88_200);
            let chunks: Vec<f32> = mono.chunks(4410).map(energy).collect();
            let (low, high) = chunks.iter().fold((f32::MAX, 0.0f32), |(lo, hi), e| (lo.min(*e), hi.max(*e)));
            high / low
        };
        assert!(wobble(SynthParams { thickness: 1.0, ..base }) > wobble(base) * 1.5);
    }

    /// A synth track with the given notes (pitch, start, length, velocity) in pattern A.
    fn phrase(synth: SynthParams, notes: &[(u8, usize, usize, f32)]) -> Project {
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let track = p.tracks[0].id;
        let notes = notes
            .iter()
            .map(|&(pitch, start, length, velocity)| crate::project::NoteSpec { pitch, start, length, velocity })
            .collect();
        p.apply(Command::SetNotes { track, pattern: 0, notes }).unwrap();
        p.apply(Command::SetSynth { track, synth }).unwrap();
        p
    }

    fn mono(buf: &[f32]) -> Vec<f32> {
        buf.chunks(2).map(|f| f[0]).collect()
    }

    fn cycles(mono: &[f32]) -> usize {
        mono.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    }

    /// Counts separate hits in a mono signal: moments where sound starts after a quiet gap.
    fn onsets(mono: &[f32], quiet_frames: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut quiet = quiet_frames;
        for (i, s) in mono.iter().enumerate() {
            if s.abs() > 0.02 {
                if quiet >= quiet_frames {
                    found.push(i);
                }
                quiet = 0;
            } else {
                quiet += 1;
            }
        }
        found
    }

    /// One track of the very short clave sound with the given pattern text.
    fn claves(steps: &str, swing: f32) -> Project {
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Clave }).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::SetSteps { track, pattern: 0, steps: steps.into() }).unwrap();
        p.apply(Command::SetSwing { swing }).unwrap();
        p
    }

    #[test]
    fn loud_and_soft_steps_change_the_level() {
        let level = |steps: &str| {
            let mut seq = sequencer(&claves(steps, 0.0));
            seq.play(Mode::Loop(0));
            energy(&render(&mut seq, 5000))
        };
        let (soft, hit, loud) = (level("o..............."), level("x..............."), level("X..............."));
        assert!(soft < hit * 0.2 && soft > 0.0, "soft {soft}, hit {hit}");
        assert!(loud > hit * 2.0, "loud {loud}, hit {hit}");
    }

    #[test]
    fn rolls_fit_several_hits_into_one_step() {
        let step = Sequencer::frames_per_step(SR as f64, 120.0); // 5512.5 frames
        for (text, hits) in [("x...............", 1), ("2...............", 2), ("3...............", 3), ("4...............", 4)] {
            let mut seq = sequencer(&claves(text, 0.0));
            seq.play(Mode::Loop(0));
            let found = onsets(&mono(&render(&mut seq, step as usize * 2)), 300);
            assert_eq!(found.len(), hits, "{text}");
            // The hits are evenly spaced and all inside the first step.
            for (n, at) in found.iter().enumerate() {
                let expected = n as f64 * step / hits as f64;
                assert!((*at as f64 - expected).abs() < 40.0, "{text}: hit {n} at {at}, expected {expected}");
            }
        }
        // Stopping mid-roll cancels the rest of it.
        let mut seq = sequencer(&claves("4...............", 0.0));
        seq.play(Mode::Loop(0));
        render(&mut seq, 500);
        seq.stop();
        // The first hit is still ringing at the start of this stretch; nothing new may begin after it.
        let later = onsets(&mono(&render(&mut seq, 8000)), 300).into_iter().filter(|at| *at > 0).count();
        assert_eq!(later, 0);
    }

    #[test]
    fn swing_delays_every_second_step_but_keeps_the_bar_length() {
        let step = Sequencer::frames_per_step(SR as f64, 120.0);
        let hits = |swing: f32| {
            let mut seq = sequencer(&claves("xxxxxxxxxxxxxxxx", swing));
            seq.play(Mode::Loop(0));
            onsets(&mono(&render(&mut seq, (step * 17.0) as usize)), 300)
        };
        let (straight, swung) = (hits(0.0), hits(1.0));
        assert_eq!((straight.len(), swung.len()), (17, 17));
        for n in (0..17).step_by(2) {
            assert!(straight[n].abs_diff(swung[n]) < 40, "even steps do not move (step {n})");
        }
        // Full swing puts the off-steps two thirds of the way through each pair.
        let late = swung[1] as f64 - straight[1] as f64;
        assert!((late - step / 3.0).abs() < 40.0, "late by {late}, expected {}", step / 3.0);
        assert!(straight[16].abs_diff(swung[16]) < 40, "the next bar starts on time");
    }

    #[test]
    fn every_shape_makes_sound_and_stays_in_range() {
        use Wave::*;
        for wave in [Saw, Square, Triangle, Sine, Pulse, Organ, Epiano, Bell, Cowbell, Noise, String] {
            for thickness in [0.0, 1.0] {
                let synth = SynthParams { wave, brightness: 0.9, attack: 0.0, release: 0.1, thickness, ..SynthParams::default() };
                let mut seq = sequencer(&phrase(synth, &[(57, 0, 8, 1.0), (64, 0, 8, 1.0)]));
                seq.play(Mode::Loop(0));
                let m = mono(&render(&mut seq, 22_050));
                assert!(m.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{wave:?}");
                assert!(energy(&m) > 5.0, "{wave:?} is too quiet: {}", energy(&m));
                let mean = m.iter().sum::<f32>() / m.len() as f32;
                assert!(mean.abs() < 0.02, "{wave:?} is off-centre by {mean}");
            }
        }
        // Pitched shapes follow the note: A3 is 220 Hz. (Bell rings an octave up, the cowbell is
        // two clashing tones, and noise has no pitch, so those three are not counted this way.)
        for (wave, expected) in [(Pulse, 220.0), (Organ, 220.0), (Epiano, 220.0)] {
            let synth = SynthParams { wave, brightness: 0.3, attack: 0.0, release: 0.1, ..SynthParams::default() };
            let mut seq = sequencer(&phrase(synth, &[(57, 0, 16, 0.8)]));
            seq.play(Mode::Loop(0));
            render(&mut seq, 11_025); // let the start of the note settle
            let found = cycles(&mono(&render(&mut seq, 44_100))) as f32;
            assert!((found - expected).abs() < expected * 0.1, "{wave:?}: {found} Hz");
        }
    }

    #[test]
    fn a_plucked_string_rings_and_fades_and_pluck_mutes_it() {
        let base = SynthParams { wave: Wave::String, brightness: 1.0, attack: 0.0, release: 0.2, ..SynthParams::default() };
        let play = |synth: SynthParams| {
            let mut seq = sequencer(&phrase(synth, &[(45, 0, 16, 0.8)]));
            seq.play(Mode::Loop(0));
            mono(&render(&mut seq, 66_150))
        };
        let open = play(base);
        let (start, later) = (energy(&open[..11_025]), energy(&open[55_125..]));
        assert!(start > 1.0, "the pluck is clearly audible ({start})");
        assert!(later > 0.0 && later < start * 0.5, "it rings on but fades ({later} vs {start})");

        let muted = play(SynthParams { pluck: 1.0, ..base });
        assert!(energy(&muted[22_050..33_075]) < energy(&open[22_050..33_075]) * 0.05, "pluck mutes the string");

        // The string is in tune: A2 is 110 Hz, so the wave repeats every 401 frames.
        // (Found by sliding the sound against itself and looking for the best match.)
        let window = &open[4410..4410 + 8000];
        let match_at = |lag: usize| -> f32 { window[..6000].iter().zip(&window[lag..]).map(|(a, b)| a * b).sum() };
        let best = (250..600).max_by(|a, b| match_at(*a).total_cmp(&match_at(*b))).unwrap();
        assert!((398..=404).contains(&best), "the string repeats every {best} frames");

        // Two strings at once keep to themselves: a chord is not a mush of one voice.
        let mut seq = sequencer(&phrase(base, &[(45, 0, 16, 0.8), (52, 0, 16, 0.8), (57, 0, 16, 0.8)]));
        seq.play(Mode::Loop(0));
        let chord = mono(&render(&mut seq, 22_050));
        assert!(energy(&chord) > energy(&open[..22_050]) * 1.5);
        assert!(chord.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
    }

    #[test]
    fn harder_notes_are_louder() {
        let synth = SynthParams { wave: Wave::Sine, brightness: 1.0, attack: 0.0, release: 0.0, ..SynthParams::default() };
        let loudness = |velocity: f32| {
            let mut seq = sequencer(&phrase(synth, &[(57, 0, 4, velocity)]));
            seq.play(Mode::Loop(0));
            energy(&render(&mut seq, 11_025))
        };
        let (soft, normal, hard) = (loudness(0.3), loudness(0.8), loudness(1.0));
        assert!(soft > 0.0 && soft < normal * 0.1, "soft {soft}, normal {normal}");
        assert!(hard > normal * 1.5);
    }

    #[test]
    fn slide_bends_from_one_note_to_the_next() {
        // A2 for two steps, then A3 (twice the frequency) for six.
        let base = SynthParams { wave: Wave::Sine, brightness: 1.0, attack: 0.0, release: 0.0, ..SynthParams::default() };
        let step = Sequencer::frames_per_step(SR as f64, 120.0) as usize;
        // Cycles in the 50 ms right after the second note starts.
        let after_change = |glide: f32| {
            let mut seq = sequencer(&phrase(SynthParams { glide, ..base }, &[(45, 0, 2, 0.8), (57, 2, 6, 0.8)]));
            seq.play(Mode::Loop(0));
            render(&mut seq, step * 2 + 30);
            cycles(&mono(&render(&mut seq, 2205)))
        };
        let (jump, slide) = (after_change(0.0), after_change(1.0));
        assert!((10..=12).contains(&jump), "without slide the new note is at 220 Hz at once ({jump} cycles)");
        assert!((6..=9).contains(&slide), "with slide it is still on its way up ({slide} cycles)");

        // With slide on, only one note sounds at a time: a chord collapses to one voice.
        let chord = [(45, 0, 8, 0.8), (52, 0, 8, 0.8), (57, 0, 8, 0.8)];
        let level = |glide: f32| {
            let mut seq = sequencer(&phrase(SynthParams { glide, ..base }, &chord));
            seq.play(Mode::Loop(0));
            energy(&render(&mut seq, 11_025))
        };
        assert!(level(0.5) < level(0.0) * 0.6);
    }

    #[test]
    fn bite_opens_the_filter_at_the_start_of_a_note() {
        // A dull saw. With Bite, the first moments are bright, then it settles back.
        let base = SynthParams { wave: Wave::Saw, brightness: 0.15, attack: 0.0, release: 0.1, ..SynthParams::default() };
        let roughness = |m: &[f32]| m.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>();
        let play = |synth: SynthParams| {
            let mut seq = sequencer(&phrase(synth, &[(45, 0, 16, 0.8)]));
            seq.play(Mode::Loop(0));
            mono(&render(&mut seq, 44_100))
        };
        let plain = play(base);
        let bitten = play(SynthParams { bite: 1.0, ..base });
        let (early_bitten, early_plain) = (roughness(&bitten[..2205]), roughness(&plain[..2205]));
        assert!(early_bitten > early_plain * 8.0, "bright at the start ({early_bitten} vs {early_plain})");
        let (late_bitten, late_plain) = (roughness(&bitten[40_000..]), roughness(&plain[40_000..]));
        assert!(late_bitten < late_plain * 1.5, "back to dull later ({late_bitten} vs {late_plain})");

        // Squelch makes the filter ring, which shows up as extra energy at its edge.
        let squelchy = play(SynthParams { resonance: 1.0, ..base });
        assert!(squelchy.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(roughness(&squelchy[20_000..]) > roughness(&plain[20_000..]) * 1.5);
    }

    #[test]
    fn pump_dips_a_track_when_the_kick_hits() {
        // A held drone plus a kick on step 8. Compare the drone just before and just after the kick.
        let build = |pump: f32, kick_volume: f32| {
            let synth = SynthParams { wave: Wave::Sine, brightness: 1.0, attack: 0.0, release: 0.1, ..SynthParams::default() };
            let mut p = phrase(synth, &[(57, 0, 16, 0.8)]);
            let drone = p.tracks[0].id;
            p.apply(Command::SetFx { track: drone, fx: Fx { pump, ..Fx::default() } }).unwrap();
            p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
            let kick = p.tracks[1].id;
            p.apply(Command::SetStep { track: kick, pattern: 0, step: 8, on: true }).unwrap();
            p.apply(Command::SetVolume { track: kick, volume: kick_volume }).unwrap();
            p
        };
        let step = Sequencer::frames_per_step(SR as f64, 120.0) as usize;
        let around_kick = |pump: f32| {
            // The kick is silent (volume 0) so only the drone is measured; it still triggers the pump.
            let mut seq = sequencer(&build(pump, 0.0));
            seq.play(Mode::Loop(0));
            render(&mut seq, step * 7);
            let before = energy(&render(&mut seq, step));
            render(&mut seq, 400); // let the dip take hold
            let after = energy(&render(&mut seq, 1000)) * step as f32 / 1000.0;
            let later = { render(&mut seq, step * 5); energy(&render(&mut seq, step)) };
            (before, after, later)
        };
        let (before, after, later) = around_kick(1.0);
        assert!(after < before * 0.1, "ducked right after the kick ({after} vs {before})");
        assert!(later > before * 0.9, "and back to normal a few steps later ({later} vs {before})");
        let (before, after, _) = around_kick(0.0);
        assert!(after > before * 0.9, "no pump, no dip");
    }

    #[test]
    fn a_closed_hat_cuts_off_an_open_one_and_human_feel_varies_hits() {
        let hats = |closed: &str| {
            let mut p = Project::empty();
            p.apply(Command::AddTrack { sound: Sound::HatOpen }).unwrap();
            p.apply(Command::AddTrack { sound: Sound::HatClosed }).unwrap();
            let (open, shut) = (p.tracks[0].id, p.tracks[1].id);
            p.apply(Command::SetSteps { track: open, pattern: 0, steps: "x...............".into() }).unwrap();
            p.apply(Command::SetSteps { track: shut, pattern: 0, steps: closed.into() }).unwrap();
            p.apply(Command::SetVolume { track: shut, volume: 0.0 }).unwrap();
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            mono(&render(&mut s, 14_000))
        };
        // The open hat rings for 0.35 s. A (silent) closed hat one step later, at frame 5512, stops it.
        let (ringing, cut) = (hats("................"), hats(".x.............."));
        assert_eq!(ringing[..5000], cut[..5000]);
        assert!(energy(&ringing[8000..12_000]) > 0.001);
        assert!(energy(&cut[8000..12_000]) < energy(&ringing[8000..12_000]) * 0.001);

        // Human feel: hits differ in loudness and start a little late; without it they are identical.
        let kicks = |amount: f32| {
            let mut p = kick_with(Fx::default());
            p.apply(Command::SetHumanize { amount }).unwrap();
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            // One kick per bar; a bar is 88 200 frames.
            let buf = mono(&render(&mut s, 6 * 88_200));
            (0..6).map(|bar| peak(&buf[bar * 88_200..(bar + 1) * 88_200])).collect::<Vec<f32>>()
        };
        let exact = kicks(0.0);
        assert!(exact.iter().all(|p| (p - exact[0]).abs() < 1.0e-4), "{exact:?}");
        let loose = kicks(1.0);
        let spread = loose.iter().cloned().fold(0.0f32, f32::max) - loose.iter().cloned().fold(1.0f32, f32::min);
        assert!(spread > 0.02 && loose.iter().all(|p| *p > exact[0] * 0.5), "{loose:?}");
    }

    #[test]
    fn sub_air_and_one_note_at_a_time_work() {
        let base = SynthParams { wave: Wave::Sine, brightness: 1.0, attack: 0.0, release: 0.05, ..SynthParams::default() };
        let play = |synth: SynthParams, notes: &[(u8, usize, usize)]| {
            let mut p = one_note(notes[0].0, notes[0].1, notes[0].2, synth);
            let track = p.tracks[0].id;
            for (pitch, start, length) in &notes[1..] {
                p.apply(Command::AddNote { track, pattern: 0, pitch: *pitch, start: *start, length: *length }).unwrap();
            }
            let mut s = sequencer(&p);
            s.play(Mode::Loop(0));
            mono(&render(&mut s, 40_000))
        };
        let crossings = |buf: &[f32]| buf.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let plain = play(base, &[(72, 0, 8)]);
        // Sub adds a tone an octave down: more energy, and it is low energy. Averaging over
        // one cycle of the note itself (84 frames at 523 Hz) removes the note and keeps what is below.
        let deep = play(SynthParams { sub: 1.0, ..base }, &[(72, 0, 8)]);
        assert!(energy(&deep) > energy(&plain) * 2.0);
        let below = |buf: &[f32]| buf[2000..20_000].windows(84).map(|w| (w.iter().sum::<f32>() / 84.0).powi(2)).sum::<f32>();
        assert!(below(&deep) > below(&plain) * 20.0 + 0.01, "{} {}", below(&deep), below(&plain));
        // Air adds hiss: far more wiggles than a pure tone has.
        let airy = play(SynthParams { noise: 1.0, ..base }, &[(72, 0, 8)]);
        assert!(crossings(&airy[2000..20_000]) > crossings(&plain[2000..20_000]) * 3);

        // Two overlapping notes: together they are louder than when the second replaces the first.
        let chord = [(60, 0, 8), (67, 2, 6)];
        let both = play(base, &chord);
        let one = play(SynthParams { mono: true, ..base }, &chord);
        let late = 20_000..30_000;
        assert!(energy(&one[late.clone()]) < energy(&both[late.clone()]) * 0.75, "{} {}", energy(&one[late.clone()]), energy(&both[late]));
        // And the note that is left is the second one, at once, with no slide.
        let alone = play(base, &[(67, 2, 6)]);
        let (a, b) = (crossings(&one[22_000..30_000]), crossings(&alone[22_000..30_000]));
        assert!((a as i32 - b as i32).abs() <= 2, "{a} {b}");
    }

    #[test]
    fn a_held_key_sounds_until_it_is_let_go() {
        let synth = SynthParams { wave: Wave::Saw, brightness: 0.8, attack: 0.0, release: 0.05, ..SynthParams::default() };
        let mut seq = sequencer(&one_note(60, 0, 1, synth));
        seq.live_on(0, 64, 0.8);
        seq.live_on(0, 67, 0.8);
        render(&mut seq, 44_100);
        assert!(peak(&render(&mut seq, 4410)) > 0.05, "a held key keeps sounding");
        seq.live_off(0, 64);
        render(&mut seq, 22_050);
        assert!(peak(&render(&mut seq, 4410)) > 0.02, "the other key is still down");
        seq.live_off(0, 67);
        render(&mut seq, 22_050);
        assert_eq!(peak(&render(&mut seq, 4410)), 0.0);
    }

    #[test]
    fn stopping_lets_go_of_held_notes() {
        let synth = SynthParams { wave: Wave::Saw, brightness: 0.8, attack: 0.0, release: 0.1, ..SynthParams::default() };
        let mut seq = sequencer(&one_note(60, 0, 16, synth));
        seq.play(Mode::Loop(0));
        assert!(peak(&render(&mut seq, 4410)) > 0.05);
        seq.stop();
        render(&mut seq, 22_050);
        assert_eq!(peak(&render(&mut seq, 4410)), 0.0);
    }
}
