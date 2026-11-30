//! The song document and the one place it can be changed.
//!
//! Every edit, whether it comes from the UI, undo/redo or (later) an MCP
//! client, is a [`Command`] applied through [`Project::apply`]. A command
//! that fails leaves the project untouched.

use serde::{Deserialize, Serialize};

pub const MAX_TRACKS: usize = 16;
/// Most notes one track can hold in one pattern.
pub const MAX_NOTES: usize = 128;
/// Steps in one bar (sixteenth notes).
pub const STEPS: usize = 16;
/// A pattern is 1, 2 or 4 bars long.
pub const MAX_PATTERN_BARS: usize = 4;

fn default_pattern_bars() -> Vec<u8> {
    vec![1; PATTERNS]
}

fn valid_pattern_bars(bars: u8) -> bool {
    matches!(bars, 1 | 2 | 4)
}
/// Pattern slots, shown as A to H. Each holds one bar of music for every track.
pub const PATTERNS: usize = 8;
/// Length of the song grid, in bars.
pub const SONG_BARS: usize = 64;
pub const MIN_BPM: f32 = 40.0;
pub const MAX_BPM: f32 = 240.0;
/// Playable range in MIDI note numbers: C2 to C6.
pub const MIN_PITCH: u8 = 36;
pub const MAX_PITCH: u8 = 84;
/// Loudness of a note when nothing else is said, on a scale from 0 to 1.
pub const DEFAULT_VELOCITY: f32 = 0.8;

fn default_velocity() -> f32 {
    DEFAULT_VELOCITY
}

/// What a drum step does. Stored as a small number so song files stay compact.
pub mod step {
    pub const OFF: u8 = 0;
    pub const HIT: u8 = 1;
    /// An accent: noticeably louder than a normal hit.
    pub const LOUD: u8 = 2;
    /// A ghost note: much quieter.
    pub const SOFT: u8 = 3;
    /// Rolls: two, three or four quick hits squeezed into the one step.
    pub const DOUBLE: u8 = 4;
    pub const TRIPLE: u8 = 5;
    pub const QUAD: u8 = 6;
    pub const MAX: u8 = QUAD;

    /// The one-character spelling used when a whole pattern is written as text.
    pub fn from_char(c: char) -> u8 {
        match c {
            'x' => HIT,
            'X' => LOUD,
            'o' => SOFT,
            '2' => DOUBLE,
            '3' => TRIPLE,
            '4' => QUAD,
            _ => OFF,
        }
    }

    pub fn to_char(kind: u8) -> char {
        match kind {
            HIT => 'x',
            LOUD => 'X',
            SOFT => 'o',
            DOUBLE => '2',
            TRIPLE => '3',
            QUAD => '4',
            _ => '.',
        }
    }
}

/// Reads drum steps from a song file. Early versions stored each step as
/// true/false; those load as plain hits.
fn steps_compat<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Vec<u8>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Cell {
        Old(bool),
        Kind(u8),
    }
    let rows = Vec::<Vec<Cell>>::deserialize(deserializer)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|cell| match cell {
                    Cell::Old(on) => on as u8,
                    Cell::Kind(kind) => kind,
                })
                .collect()
        })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    Kick,
    Snare,
    Clap,
    HatClosed,
    HatOpen,
    Tom,
    Bass,
    Bleep,
    DeepKick,
    HardKick,
    Rim,
    Cowbell,
    Crash,
    Shaker,
    Conga,
    Zap,
    TrapSnare,
    Snap,
    Ride,
    Tambourine,
    Clave,
    Bongo,
    Impact,
    TomLow,
    TomHigh,
    Timbale,
    Triangle,
    SubDrop,
    Riser,
}

impl Sound {
    pub const ALL: [Sound; 29] = [
        Sound::Kick,
        Sound::Snare,
        Sound::Clap,
        Sound::HatClosed,
        Sound::HatOpen,
        Sound::Tom,
        Sound::Bass,
        Sound::Bleep,
        Sound::DeepKick,
        Sound::HardKick,
        Sound::Rim,
        Sound::Cowbell,
        Sound::Crash,
        Sound::Shaker,
        Sound::Conga,
        Sound::Zap,
        Sound::TrapSnare,
        Sound::Snap,
        Sound::Ride,
        Sound::Tambourine,
        Sound::Clave,
        Sound::Bongo,
        Sound::Impact,
        Sound::TomLow,
        Sound::TomHigh,
        Sound::Timbale,
        Sound::Triangle,
        Sound::SubDrop,
        Sound::Riser,
    ];

    pub fn index(self) -> usize {
        Sound::ALL.iter().position(|s| *s == self).unwrap()
    }

    /// Kicks are what the Pump effect listens for.
    pub fn is_kick(self) -> bool {
        matches!(self, Sound::Kick | Sound::DeepKick | Sound::HardKick)
    }

    pub fn label(self) -> &'static str {
        match self {
            Sound::Kick => "Kick",
            Sound::Snare => "Snare",
            Sound::Clap => "Clap",
            Sound::HatClosed => "Hi-hat",
            Sound::HatOpen => "Open hat",
            Sound::Tom => "Tom",
            Sound::Bass => "Bass",
            Sound::Bleep => "Bleep",
            Sound::DeepKick => "Deep kick",
            Sound::HardKick => "Hard kick",
            Sound::Rim => "Rim click",
            Sound::Cowbell => "Cowbell",
            Sound::Crash => "Crash",
            Sound::Shaker => "Shaker",
            Sound::Conga => "Conga",
            Sound::Zap => "Zap",
            Sound::TrapSnare => "Trap snare",
            Sound::Snap => "Finger snap",
            Sound::Ride => "Ride",
            Sound::Tambourine => "Tambourine",
            Sound::Clave => "Clave",
            Sound::Bongo => "Bongo",
            Sound::Impact => "Impact",
            Sound::TomLow => "Low tom",
            Sound::TomHigh => "High tom",
            Sound::Timbale => "Timbale",
            Sound::Triangle => "Triangle",
            Sound::SubDrop => "Sub drop",
            Sound::Riser => "Riser",
        }
    }

    /// The family a sound belongs to, for grouping long lists.
    pub fn group(self) -> &'static str {
        use Sound::*;
        match self {
            Kick | DeepKick | HardKick => "Kicks",
            Snare | TrapSnare | Clap | Snap | Rim => "Snares and claps",
            HatClosed | HatOpen | Shaker | Tambourine | Ride | Crash | Triangle => "Hats and cymbals",
            Tom | TomLow | TomHigh | Conga | Bongo | Timbale | Clave | Cowbell => "Percussion",
            Bass | Bleep | Zap | Impact | SubDrop | Riser => "Extras",
        }
    }
}

impl Scale {
    /// The notes of the scale, as semitones above its root.
    pub fn steps(self) -> &'static [u8] {
        match self {
            Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Scale::Pentatonic => &[0, 2, 4, 7, 9],
            Scale::MinorPentatonic => &[0, 3, 5, 7, 10],
            Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scale::Phrygian => &[0, 1, 3, 5, 7, 8, 10],
            Scale::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Scale::HarmonicMinor => &[0, 2, 3, 5, 7, 8, 11],
            Scale::Blues => &[0, 3, 5, 6, 7, 10],
        }
    }

    /// Whether `pitch` belongs to this scale when it starts on `root` (0 is C).
    pub fn has(self, root: u8, pitch: u8) -> bool {
        self.steps().contains(&((pitch + 12 - root % 12) % 12))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wave {
    Saw,
    Square,
    Triangle,
    Sine,
    /// A thin, nasal square wave.
    Pulse,
    /// Several pure tones stacked, like organ drawbars.
    Organ,
    /// Electric piano: a bell-like start that mellows as the note rings.
    Epiano,
    Bell,
    /// Two clashing square waves: the pitched cowbell of phonk.
    Cowbell,
    /// Hiss with no pitch, for sweeps, wind and snare-like hits.
    Noise,
    /// A plucked string (guitar, bass guitar, harp), modelled rather than drawn.
    String,
}

/// The synth's controls. The knobs run from 0 to 1; `octave` from -2 to 2.
/// Fields added after the first version default to "off", so older song
/// files and shorter commands keep working.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SynthParams {
    pub wave: Wave,
    pub brightness: f32,
    pub attack: f32,
    pub release: f32,
    /// Adds two slightly detuned copies of the sound, for a wide, fat tone.
    #[serde(default)]
    pub thickness: f32,
    /// How quickly a held note dies away: 0 holds forever, 1 is a short pluck.
    #[serde(default)]
    pub pluck: f32,
    /// Shifts every note up or down by whole octaves.
    #[serde(default)]
    pub octave: i8,
    /// Slide: above 0 the synth plays one note at a time and bends from each
    /// note to the next; higher is slower. Overlapping notes are tied together.
    #[serde(default)]
    pub glide: f32,
    /// Squelch: how sharply the filter rings at its edge.
    #[serde(default)]
    pub resonance: f32,
    /// Bite: how far the filter jumps open at the start of each note before closing again.
    #[serde(default)]
    pub bite: f32,
    /// How long Bite takes to close, 0 to 1. At 0 it follows Pluck, as it always did.
    #[serde(default)]
    pub bite_time: f32,
    /// Sub: a pure, deep tone an octave below every note, for weight.
    #[serde(default)]
    pub sub: f32,
    /// Air: a layer of hiss mixed into every note, for breath and grit.
    #[serde(default)]
    pub noise: f32,
    /// One note at a time, each new note cutting off the last, without sliding.
    #[serde(default)]
    pub mono: bool,
}

impl Default for SynthParams {
    fn default() -> Self {
        SynthParams {
            wave: Wave::Saw,
            brightness: 0.6,
            attack: 0.05,
            release: 0.3,
            thickness: 0.0,
            pluck: 0.0,
            octave: 0,
            glide: 0.0,
            resonance: 0.0,
            bite: 0.0,
            bite_time: 0.0,
            sub: 0.0,
            noise: 0.0,
            mono: false,
        }
    }
}

impl SynthParams {
    fn is_finite(&self) -> bool {
        let knobs = [
            self.brightness, self.attack, self.release, self.thickness, self.pluck, self.glide,
            self.resonance, self.bite, self.bite_time, self.sub, self.noise,
        ];
        knobs.iter().all(|v| v.is_finite())
    }

    fn clamped(self) -> Self {
        SynthParams {
            wave: self.wave,
            brightness: self.brightness.clamp(0.0, 1.0),
            attack: self.attack.clamp(0.0, 1.0),
            release: self.release.clamp(0.0, 1.0),
            thickness: self.thickness.clamp(0.0, 1.0),
            pluck: self.pluck.clamp(0.0, 1.0),
            octave: self.octave.clamp(-2, 2),
            glide: self.glide.clamp(0.0, 1.0),
            resonance: self.resonance.clamp(0.0, 1.0),
            bite: self.bite.clamp(0.0, 1.0),
            bite_time: self.bite_time.clamp(0.0, 1.0),
            sub: self.sub.clamp(0.0, 1.0),
            noise: self.noise.clamp(0.0, 1.0),
            mono: self.mono,
        }
    }
}

/// At most this many sweeps per track.
pub const MAX_SWEEPS: usize = 8;

/// What a wobble moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WobbleTarget {
    #[default]
    Off,
    /// Louder and quieter (tremolo, or a rhythmic chop).
    Volume,
    /// From side to side.
    Pan,
    /// Brighter and duller, by closing and opening the high cut.
    Filter,
}

/// How a wobble moves through each cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WobbleShape {
    /// Gently there and back.
    #[default]
    Smooth,
    /// Starts full, falls away, then snaps back.
    Ramp,
    /// On for half the cycle, off for the other half.
    Chop,
}

/// Wobble: moves one thing about a track back and forth in time with the
/// music, over and over (what synth people call an LFO).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Wobble {
    #[serde(default)]
    pub target: WobbleTarget,
    /// Length of one back-and-forth in steps: 4 is once a beat, 16 once a bar.
    #[serde(default = "default_wobble_steps")]
    pub steps: u8,
    /// How far it moves, 0 to 1.
    #[serde(default = "default_wobble_depth")]
    pub depth: f32,
    #[serde(default)]
    pub shape: WobbleShape,
}

fn default_wobble_steps() -> u8 {
    4
}

fn default_wobble_depth() -> f32 {
    0.5
}

impl Default for Wobble {
    fn default() -> Self {
        Wobble { target: WobbleTarget::Off, steps: 4, depth: 0.5, shape: WobbleShape::Smooth }
    }
}

impl Wobble {
    fn clamped(self) -> Self {
        Wobble { steps: self.steps.clamp(1, 64), depth: self.depth.clamp(0.0, 1.0), ..self }
    }

    pub fn is_default(&self) -> bool {
        *self == Wobble::default()
    }
}

/// A setting a sweep can move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SweepTarget {
    /// 0 (silent) to 1 (the track's own volume).
    Volume,
    Pan,
    Drive,
    Echo,
    Reverb,
    Crush,
    LowCut,
    HighCut,
    Bass,
    Treble,
    Chorus,
    Mid,
    Flanger,
    Phaser,
    Width,
}

impl SweepTarget {
    /// Lowest value this setting takes; the highest is always 1.
    pub fn lowest(self) -> f32 {
        match self {
            SweepTarget::Pan | SweepTarget::Bass | SweepTarget::Treble | SweepTarget::Mid => -1.0,
            _ => 0.0,
        }
    }
}

/// Sweep: slides one setting of a track from one value to another during
/// part of the song (a fade-in, a filter opening before the drop). Outside
/// those bars the setting is whatever the track is set to. Song mode only.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    pub what: SweepTarget,
    /// First bar of the slide (the song's first bar is 0).
    pub from_bar: usize,
    /// The bar where it has arrived; the slide runs up to its start.
    pub until_bar: usize,
    pub from: f32,
    pub to: f32,
}

/// A track's effects, each from 0 (off) to 1.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Fx {
    /// Distortion: makes the sound louder, grittier and more aggressive.
    #[serde(default)]
    pub drive: f32,
    /// How much of the track is sent to the echo.
    #[serde(default)]
    pub echo: f32,
    /// How much of the track is sent to the reverb (the sound of a big room).
    #[serde(default)]
    pub reverb: f32,
    /// How far the track dips each time a kick drum hits, then swells back.
    #[serde(default)]
    pub pump: f32,
    /// Bitcrusher: a gritty, stepped, old-computer sound.
    #[serde(default)]
    pub crush: f32,
    /// Removes lows (0 nothing, 1 everything below about 2 kHz).
    #[serde(default)]
    pub low_cut: f32,
    /// Removes highs (0 nothing, 1 everything above about 200 Hz).
    #[serde(default)]
    pub high_cut: f32,
    /// Bass and treble, each from -1 (less) through 0 (as it is) to 1 (more).
    #[serde(default)]
    pub bass: f32,
    #[serde(default)]
    pub treble: f32,
    /// Compressor: evens out loud and quiet, making the track fuller.
    #[serde(default)]
    pub squash: f32,
    /// Chorus: a wavering copy that thickens the sound and spreads it left and right.
    #[serde(default)]
    pub chorus: f32,
    /// The middle of the sound (around 1 kHz, where voices sit), from -1 (less) to 1 (more).
    #[serde(default)]
    pub mid: f32,
    /// Flanger: a sweeping, jet-plane whoosh.
    #[serde(default)]
    pub flanger: f32,
    /// Phaser: a slow, swirling, hollow movement.
    #[serde(default)]
    pub phaser: f32,
    /// Width: spreads the sound out to the sides.
    #[serde(default)]
    pub width: f32,
}

impl Fx {
    fn is_finite(&self) -> bool {
        let all = [
            self.drive, self.echo, self.reverb, self.pump, self.crush, self.low_cut, self.high_cut, self.bass,
            self.treble, self.squash, self.chorus, self.mid, self.flanger, self.phaser, self.width,
        ];
        all.iter().all(|v| v.is_finite())
    }

    fn clamped(self) -> Self {
        Fx {
            drive: self.drive.clamp(0.0, 1.0),
            echo: self.echo.clamp(0.0, 1.0),
            reverb: self.reverb.clamp(0.0, 1.0),
            pump: self.pump.clamp(0.0, 1.0),
            crush: self.crush.clamp(0.0, 1.0),
            low_cut: self.low_cut.clamp(0.0, 1.0),
            high_cut: self.high_cut.clamp(0.0, 1.0),
            bass: self.bass.clamp(-1.0, 1.0),
            treble: self.treble.clamp(-1.0, 1.0),
            squash: self.squash.clamp(0.0, 1.0),
            chorus: self.chorus.clamp(0.0, 1.0),
            mid: self.mid.clamp(-1.0, 1.0),
            flanger: self.flanger.clamp(0.0, 1.0),
            phaser: self.phaser.clamp(0.0, 1.0),
            width: self.width.clamp(0.0, 1.0),
        }
    }
}

/// One note in the piano roll. `start` and `length` are counted in steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: u32,
    pub pitch: u8,
    pub start: usize,
    pub length: usize,
    /// How hard the note is played, from 0 (barely) to 1 (full force).
    #[serde(default = "default_velocity")]
    pub velocity: f32,
}

/// Which notes belong to the song's key. The piano roll uses this to hide
/// notes that would sound wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Major,
    Minor,
    Pentatonic,
    MinorPentatonic,
    Chromatic,
    Phrygian,
    Dorian,
    HarmonicMinor,
    Blues,
}

/// An instrument plugin (VST3) installed on the computer, playing a track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSlot {
    /// Where the plugin lives on disk.
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    /// The plugin's own settings (its sound), exactly as the plugin saved
    /// them, as base64 text. Empty until the plugin has been asked.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub state: String,
}

impl PluginSlot {
    /// Whether the details are small enough to keep in a song.
    fn fits(&self) -> bool {
        self.path.len() <= MAX_PLUGIN_PATH
            && self.name.len() <= 256
            && self.vendor.len() <= 256
            && self.state.len() <= MAX_PLUGIN_STATE
    }
}

/// Longest plugin path a song may carry.
const MAX_PLUGIN_PATH: usize = 2048;
/// Largest plugin state a song may carry (base64 characters).
pub const MAX_PLUGIN_STATE: usize = 24 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// `steps[pattern][step]` holds a [`step`] kind.
    Drum {
        sound: Sound,
        #[serde(deserialize_with = "steps_compat")]
        steps: Vec<Vec<u8>>,
    },
    /// `notes[pattern]` is that pattern's list of notes. With a `plugin`,
    /// that plugin plays the notes instead of the built-in synth.
    Synth {
        synth: SynthParams,
        notes: Vec<Vec<Note>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plugin: Option<PluginSlot>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    /// When any track is soloed, only the soloed tracks are heard.
    #[serde(default)]
    pub solo: bool,
    /// Left/right position: -1 is fully left, 0 the middle, 1 fully right.
    #[serde(default)]
    pub pan: f32,
    /// Pitch shift in semitones (-24 to 24). Drum sounds play faster or
    /// slower; synth and plugin tracks play every note that much higher or lower.
    #[serde(default)]
    pub tune: i8,
    #[serde(default)]
    pub fx: Fx,
    /// An effect plugin that this track's sound passes through, after
    /// Crunch and before Pump, Echo and Space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<PluginSlot>,
    /// How much of the sound comes from the effect plugin: 1 is all of it, 0 none.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub effect_amount: f32,
    /// Something about the track that keeps moving back and forth.
    #[serde(default, skip_serializing_if = "Wobble::is_default")]
    pub wobble: Wobble,
    /// Settings that slide during parts of the song.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sweeps: Vec<Sweep>,
    pub source: Source,
    /// The song grid row for this track: which pattern it plays in each bar,
    /// or `None` to stay silent.
    pub song: Vec<Option<usize>>,
}

/// Settings of the shared echo and reverb.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Mix {
    /// Gap between echo repeats, in steps (sixteenth notes): 2 is an eighth
    /// note, 3 a dotted eighth, 4 a quarter note, and so on up to 8.
    pub echo_steps: u8,
    /// How much of each repeat feeds the next, 0 to 0.9: low dies away fast, high keeps going.
    pub echo_feedback: f32,
    /// Size of the reverb's room, 0 (a small room) to 1 (a cathedral).
    pub reverb_size: f32,
    /// How bright the echo's repeats stay: 0 gets dull fast (old tape), 1 stays crisp.
    #[serde(default = "half")]
    pub echo_tone: f32,
    /// Triplet feel: the repeats come a third sooner, so three fit where two did.
    #[serde(default)]
    pub echo_triplet: bool,
    /// How bright the reverb's tail is: 0 is a dark hall, 1 a bright, metallic plate.
    #[serde(default = "half")]
    pub reverb_tone: f32,
    /// The gap before the reverb starts, 0 (at once) to 1 (about an eighth of a
    /// second), which keeps the sound itself clear in front of its tail.
    #[serde(default)]
    pub reverb_gap: f32,
    /// How fast pumped tracks swell back after a kick: 0 slow and heavy, 1 quick and tight.
    #[serde(default = "half")]
    pub pump_speed: f32,
}

fn half() -> f32 {
    0.5
}

fn one() -> f32 {
    1.0
}

fn is_one(value: &f32) -> bool {
    *value == 1.0
}

impl Default for Mix {
    fn default() -> Self {
        Mix {
            echo_steps: 3,
            echo_feedback: 0.55,
            reverb_size: 0.55,
            echo_tone: 0.5,
            echo_triplet: false,
            reverb_tone: 0.5,
            reverb_gap: 0.0,
            pump_speed: 0.5,
        }
    }
}

impl Mix {
    fn is_finite(&self) -> bool {
        [self.echo_feedback, self.reverb_size, self.echo_tone, self.reverb_tone, self.reverb_gap, self.pump_speed]
            .iter()
            .all(|v| v.is_finite())
    }

    fn clamped(self) -> Self {
        Mix {
            echo_steps: self.echo_steps.clamp(1, 8),
            echo_feedback: self.echo_feedback.clamp(0.0, 0.9),
            reverb_size: self.reverb_size.clamp(0.0, 1.0),
            echo_tone: self.echo_tone.clamp(0.0, 1.0),
            echo_triplet: self.echo_triplet,
            reverb_tone: self.reverb_tone.clamp(0.0, 1.0),
            reverb_gap: self.reverb_gap.clamp(0.0, 1.0),
            pump_speed: self.pump_speed.clamp(0.0, 1.0),
        }
    }
}

/// Longest name a track may have.
const MAX_NAME: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub bpm: f32,
    /// Shuffle: 0 is straight; at 1 every second step is played late, in a triplet feel.
    #[serde(default)]
    pub swing: f32,
    /// Human feel, 0 to 1: small differences in how hard and how exactly on time each hit lands.
    #[serde(default)]
    pub humanize: f32,
    /// Key of the song as a pitch class: 0 is C, 9 is A.
    pub root: u8,
    pub scale: Scale,
    /// Length of each pattern in bars: 1, 2 or 4.
    #[serde(default = "default_pattern_bars")]
    pub pattern_bars: Vec<u8>,
    /// Settings of the echo and reverb that every track can send sound to.
    #[serde(default)]
    pub mix: Mix,
    pub tracks: Vec<Track>,
    next_id: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    SetBpm { bpm: f32 },
    SetSwing { swing: f32 },
    /// Human feel, 0 (machine-exact) to 1 (loose).
    SetHumanize { amount: f32 },
    SetScale { root: u8, scale: Scale },
    SetStep { track: u32, pattern: usize, step: usize, on: bool },
    /// Sets what one drum step does: a [`step`] kind from 0 (off) to 6.
    SetStepKind { track: u32, pattern: usize, step: usize, kind: u8 },
    SetVolume { track: u32, volume: f32 },
    SetMuted { track: u32, muted: bool },
    /// Solo: while any track is soloed, only soloed tracks are heard.
    SetSolo { track: u32, solo: bool },
    /// Left/right position, -1 (left) to 1 (right).
    SetPan { track: u32, pan: f32 },
    /// Pitch shift in semitones, -24 to 24.
    SetTune { track: u32, semitones: i8 },
    RenameTrack { track: u32, name: String },
    /// Adds a copy of a track (sound, settings, patterns and song row) right below it.
    DuplicateTrack { track: u32 },
    /// Moves a track to position `to` in the list (0 is the top).
    MoveTrack { track: u32, to: usize },
    /// Sets the shared echo and reverb.
    SetMix { mix: Mix },
    SetFx { track: u32, fx: Fx },
    /// How much of a track's sound its effect plugin replaces, 0 to 1.
    SetEffectAmount { track: u32, amount: f32 },
    /// Moves volume, left/right position or brightness back and forth in time with the music.
    SetWobble { track: u32, wobble: Wobble },
    /// Replaces the track's list of sweeps (settings that slide during parts of the song).
    SetSweeps { track: u32, sweeps: Vec<Sweep> },
    AddTrack { sound: Sound },
    AddSynth,
    RemoveTrack { track: u32 },
    AddNote { track: u32, pattern: usize, pitch: u8, start: usize, length: usize },
    MoveNote { track: u32, pattern: usize, note: u32, pitch: u8, start: usize, length: usize },
    RemoveNote { track: u32, pattern: usize, note: u32 },
    /// Sets how hard one note is played, from 0 to 1.
    SetVelocity { track: u32, pattern: usize, note: u32, velocity: f32 },
    SetSynth { track: u32, synth: SynthParams },
    /// Has a plugin play this synth track's notes, or (with `plugin` left
    /// out) goes back to the built-in synth. The notes stay as they are.
    SetPlugin {
        track: u32,
        #[serde(default)]
        plugin: Option<PluginSlot>,
    },
    /// Runs this track's sound through an effect plugin, or (with `plugin`
    /// left out) removes it. Works on drum and synth tracks alike.
    SetEffect {
        track: u32,
        #[serde(default)]
        plugin: Option<PluginSlot>,
    },
    /// Makes a pattern 1, 2 or 4 bars long. Growing repeats what is there to
    /// fill the new bars; shrinking drops what no longer fits.
    SetPatternBars { pattern: usize, bars: u8 },
    /// Empties one pattern on every track.
    ClearPattern { pattern: usize },
    /// Replaces pattern `to` with a copy of pattern `from`.
    CopyPattern { from: usize, to: usize },
    /// Sets one block of the song grid.
    SetCell { track: u32, bar: usize, pattern: Option<usize> },
    /// Sets a whole bar of the song grid, on every track.
    SetBar { bar: usize, pattern: Option<usize> },
    ClearSong,
    /// Replaces all 16 steps of a drum pattern. `steps` is 16 characters:
    /// `x` hit, `X` loud, `o` soft, `2` `3` `4` rolls, anything else a rest.
    SetSteps { track: u32, pattern: usize, steps: String },
    /// Replaces all notes of a synth pattern.
    SetNotes { track: u32, pattern: usize, notes: Vec<NoteSpec> },
    /// Writes part of a track's song row, starting at `bar`. `patterns` has
    /// one character per bar: a letter `A` to `H`, or `.` for silence.
    SetSongRow {
        track: u32,
        #[serde(default)]
        bar: usize,
        patterns: String,
    },
}

/// A note without an id, as given when writing a whole pattern at once.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NoteSpec {
    pub pitch: u8,
    pub start: usize,
    pub length: usize,
    #[serde(default = "default_velocity")]
    pub velocity: f32,
}

/// Checks a list of sweeps and pulls their values into range.
fn checked_sweeps(sweeps: Vec<Sweep>) -> Result<Vec<Sweep>, String> {
    if sweeps.len() > MAX_SWEEPS {
        return Err(format!("A track can have at most {MAX_SWEEPS} sweeps"));
    }
    sweeps
        .into_iter()
        .map(|sweep| {
            if !sweep.from.is_finite() || !sweep.to.is_finite() {
                return Err("Sweep values must be numbers".to_string());
            }
            if sweep.from_bar >= sweep.until_bar || sweep.until_bar > SONG_BARS {
                return Err(format!(
                    "A sweep needs from_bar before until_bar, both within the {SONG_BARS}-bar song (bars count from 0)"
                ));
            }
            let lowest = sweep.what.lowest();
            Ok(Sweep { from: sweep.from.clamp(lowest, 1.0), to: sweep.to.clamp(lowest, 1.0), ..sweep })
        })
        .collect()
}

fn check_pattern(pattern: usize) -> Result<(), String> {
    if pattern >= PATTERNS {
        return Err(format!("Pattern {pattern} does not exist; there are {PATTERNS}"));
    }
    Ok(())
}

fn check_cell(bar: usize, pattern: Option<usize>) -> Result<(), String> {
    if bar >= SONG_BARS {
        return Err(format!("Bar {bar} is past the end of the {SONG_BARS}-bar song"));
    }
    pattern.map_or(Ok(()), check_pattern)
}

/// Checks a note's position and returns its length, shortened if needed so
/// the note ends with the pattern.
fn fit_note(pitch: u8, start: usize, length: usize, steps: usize) -> Result<usize, String> {
    if !(MIN_PITCH..=MAX_PITCH).contains(&pitch) {
        return Err(format!("Pitch {pitch} is outside the playable range {MIN_PITCH}-{MAX_PITCH}"));
    }
    if start >= steps {
        return Err(format!("Step {start} is outside the {steps}-step pattern"));
    }
    if length == 0 {
        return Err("A note must be at least one step long".into());
    }
    Ok(length.min(steps - start))
}

impl Project {
    pub fn empty() -> Self {
        Project {
            bpm: 120.0,
            swing: 0.0,
            humanize: 0.0,
            root: 9, scale: Scale::Minor,
            pattern_bars: default_pattern_bars(),
            mix: Mix::default(),
            tracks: Vec::new(),
            next_id: 1,
        }
    }

    /// A small starter beat, so pressing Play makes music straight away.
    pub fn starter() -> Self {
        let mut p = Project::empty();
        let rows: [(Sound, &str); 4] = [
            (Sound::Kick, "x...x...x...x..."),
            (Sound::Clap, "....x.......x..."),
            (Sound::HatClosed, "..x...x...x...x."),
            (Sound::Bass, "x..x..x...x..x.."),
        ];
        for (sound, hits) in rows {
            p.apply(Command::AddTrack { sound }).unwrap();
            let track = p.tracks.last().unwrap().id;
            for (step, c) in hits.chars().enumerate() {
                p.apply(Command::SetStep { track, pattern: 0, step, on: c == 'x' }).unwrap();
            }
        }
        // A short melody in A minor, matching the bass.
        p.apply(Command::AddSynth).unwrap();
        let synth = p.tracks.last().unwrap().id;
        for (pitch, start, length) in [(57, 0, 2), (60, 3, 2), (64, 6, 3), (62, 10, 2), (60, 12, 3)] {
            p.apply(Command::AddNote { track: synth, pattern: 0, pitch, start, length }).unwrap();
        }
        // An eight-bar song that builds up: drums, then clap and bass, then the melody.
        for (index, first_bar) in [0, 2, 0, 2, 4].into_iter().enumerate() {
            for bar in first_bar..8 {
                p.tracks[index].song[bar] = Some(0);
            }
        }
        p
    }

    /// An empty song with a basic set of instruments, ready to fill in.
    pub fn blank() -> Self {
        let mut p = Project::empty();
        for sound in [Sound::Kick, Sound::Snare, Sound::HatClosed, Sound::Clap] {
            p.apply(Command::AddTrack { sound }).unwrap();
        }
        p.apply(Command::AddSynth).unwrap();
        p
    }

    /// Checks a project that came from a file. Settings that are merely out
    /// of range are pulled back in; anything structurally wrong is refused,
    /// because the rest of the app relies on these limits.
    pub fn validated(mut self) -> Result<Project, String> {
        fn damaged(what: &str) -> String {
            format!("That song file is damaged ({what})")
        }
        let finite = |values: &[f32]| values.iter().all(|v| v.is_finite());

        if !finite(&[self.bpm, self.swing]) || self.root > 11 {
            return Err(damaged("bad tempo or key"));
        }
        self.bpm = self.bpm.clamp(MIN_BPM, MAX_BPM);
        self.swing = self.swing.clamp(0.0, 1.0);
        self.humanize = if self.humanize.is_finite() { self.humanize.clamp(0.0, 1.0) } else { 0.0 };
        if !self.mix.is_finite() {
            return Err(damaged("bad echo or reverb settings"));
        }
        self.mix = self.mix.clamped();
        if self.tracks.len() > MAX_TRACKS {
            return Err(damaged("too many tracks"));
        }
        if self.pattern_bars.len() != PATTERNS || !self.pattern_bars.iter().all(|b| valid_pattern_bars(*b)) {
            return Err(damaged("bad pattern lengths"));
        }
        let lengths: Vec<usize> = (0..PATTERNS).map(|p| self.pattern_steps(p)).collect();

        let mut ids = std::collections::HashSet::new();
        for track in &mut self.tracks {
            if !ids.insert(track.id) {
                return Err(damaged("two things share an id"));
            }
            if !finite(&[track.volume]) || !track.fx.is_finite() {
                return Err(damaged("bad volume or effects"));
            }
            if !finite(&[track.pan]) || track.name.chars().count() > 256 {
                return Err(damaged("bad track details"));
            }
            track.volume = track.volume.clamp(0.0, 1.0);
            track.pan = track.pan.clamp(-1.0, 1.0);
            track.tune = track.tune.clamp(-24, 24);
            track.fx = track.fx.clamped();
            track.effect_amount = if track.effect_amount.is_finite() { track.effect_amount.clamp(0.0, 1.0) } else { 1.0 };
            if !track.wobble.depth.is_finite() {
                return Err(damaged("bad wobble"));
            }
            track.wobble = track.wobble.clamped();
            track.sweeps = checked_sweeps(std::mem::take(&mut track.sweeps)).map_err(|_| damaged("bad sweeps"))?;
            if track.effect.as_ref().is_some_and(|p| !p.fits()) {
                return Err(damaged("bad plugin details"));
            }
            if track.song.len() != SONG_BARS || track.song.iter().flatten().any(|p| *p >= PATTERNS) {
                return Err(damaged("bad song grid"));
            }
            match &mut track.source {
                Source::Drum { steps, .. } => {
                    let fits = |(row, len): (&Vec<u8>, &usize)| row.len() == *len && row.iter().all(|k| *k <= step::MAX);
                    if steps.len() != PATTERNS || !steps.iter().zip(&lengths).all(fits) {
                        return Err(damaged("bad drum pattern"));
                    }
                }
                Source::Synth { synth, notes, plugin } => {
                    if !synth.is_finite() {
                        return Err(damaged("bad synth settings"));
                    }
                    if plugin.as_ref().is_some_and(|p| !p.fits()) {
                        return Err(damaged("bad plugin details"));
                    }
                    *synth = synth.clamped();
                    if notes.len() != PATTERNS || notes.iter().any(|n| n.len() > MAX_NOTES) {
                        return Err(damaged("bad note pattern"));
                    }
                    for (note, limit) in notes.iter_mut().zip(&lengths).flat_map(|(list, len)| list.iter_mut().map(move |n| (n, *len))) {
                        if !ids.insert(note.id) {
                            return Err(damaged("two things share an id"));
                        }
                        if !note.velocity.is_finite() {
                            return Err(damaged("bad note loudness"));
                        }
                        note.velocity = note.velocity.clamp(0.0, 1.0);
                        if fit_note(note.pitch, note.start, note.length, limit) != Ok(note.length) {
                            return Err(damaged("a note is out of range"));
                        }
                    }
                }
            }
        }
        let highest = ids.into_iter().max().unwrap_or(0);
        self.next_id = highest.checked_add(1).ok_or_else(|| damaged("ids are too large"))?;
        Ok(self)
    }

    /// How many steps pattern `pattern` has (16 per bar).
    pub fn pattern_steps(&self, pattern: usize) -> usize {
        STEPS * self.pattern_bars[pattern] as usize
    }

    /// Stores a plugin's own settings on its track, so they are saved with
    /// the song. This is bookkeeping rather than an edit, so it is not a
    /// command and does not create an undo step. Returns whether anything changed.
    ///
    /// `effect` says which of the track's plugins is meant: its effect
    /// plugin, or the instrument plugin that plays its notes.
    pub fn set_plugin_state(&mut self, track: u32, effect: bool, state: String) -> bool {
        if state.len() > MAX_PLUGIN_STATE {
            return false;
        }
        let Some(t) = self.tracks.iter_mut().find(|t| t.id == track) else { return false };
        let slot = match (effect, &mut t.source) {
            (true, _) => t.effect.as_mut(),
            (false, Source::Synth { plugin, .. }) => plugin.as_mut(),
            (false, Source::Drum { .. }) => None,
        };
        let Some(slot) = slot else { return false };
        let changed = slot.state != state;
        slot.state = state;
        changed
    }

    /// Number of bars up to and including the last block in the song grid.
    pub fn song_bars(&self) -> usize {
        self.tracks
            .iter()
            .filter_map(|t| t.song.iter().rposition(|cell| cell.is_some()))
            .map(|last| last + 1)
            .max()
            .unwrap_or(0)
    }

    fn take_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn push_track(&mut self, name: &str, source: Source) -> u32 {
        let id = self.take_id();
        self.tracks.push(Track {
            id,
            name: name.to_string(),
            volume: 0.8,
            muted: false,
            solo: false,
            pan: 0.0,
            tune: 0,
            fx: Fx::default(),
            effect: None,
            effect_amount: 1.0,
            wobble: Wobble::default(),
            sweeps: Vec::new(),
            source,
            song: vec![None; SONG_BARS],
        });
        id
    }

    fn track_mut(&mut self, id: u32) -> Result<&mut Track, String> {
        self.tracks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("There is no track with id {id}"))
    }

    fn steps_mut(&mut self, id: u32, pattern: usize) -> Result<&mut Vec<u8>, String> {
        check_pattern(pattern)?;
        match &mut self.track_mut(id)?.source {
            Source::Drum { steps, .. } => Ok(&mut steps[pattern]),
            Source::Synth { .. } => Err("That track plays notes, not steps".into()),
        }
    }

    fn notes_mut(&mut self, id: u32, pattern: usize) -> Result<&mut Vec<Note>, String> {
        check_pattern(pattern)?;
        match &mut self.track_mut(id)?.source {
            Source::Synth { notes, .. } => Ok(&mut notes[pattern]),
            Source::Drum { .. } => Err("That track plays steps, not notes".into()),
        }
    }

    fn check_room_for_track(&self) -> Result<(), String> {
        if self.tracks.len() >= MAX_TRACKS {
            return Err(format!("A song can have at most {MAX_TRACKS} tracks for now"));
        }
        Ok(())
    }

    pub fn apply(&mut self, command: Command) -> Result<(), String> {
        match command {
            Command::SetBpm { bpm } => {
                if !bpm.is_finite() {
                    return Err("BPM must be a number".into());
                }
                self.bpm = bpm.clamp(MIN_BPM, MAX_BPM);
            }
            Command::SetHumanize { amount } => {
                if !amount.is_finite() {
                    return Err("Human feel must be a number".into());
                }
                self.humanize = amount.clamp(0.0, 1.0);
            }
            Command::SetSwing { swing } => {
                if !swing.is_finite() {
                    return Err("Swing must be a number".into());
                }
                self.swing = swing.clamp(0.0, 1.0);
            }
            Command::SetScale { root, scale } => {
                if root > 11 {
                    return Err("The key must be between 0 (C) and 11 (B)".into());
                }
                self.root = root;
                self.scale = scale;
            }
            Command::SetStep { track, pattern, step, on } => {
                let cell = self
                    .steps_mut(track, pattern)?
                    .get_mut(step)
                    .ok_or_else(|| format!("Step {step} is outside the {STEPS}-step pattern"))?;
                *cell = on as u8;
            }
            Command::SetStepKind { track, pattern, step, kind } => {
                if kind > step::MAX {
                    return Err(format!("Step kinds run from 0 (off) to {}", step::MAX));
                }
                let cell = self
                    .steps_mut(track, pattern)?
                    .get_mut(step)
                    .ok_or_else(|| format!("Step {step} is outside the {STEPS}-step pattern"))?;
                *cell = kind;
            }
            Command::SetVolume { track, volume } => {
                if !volume.is_finite() {
                    return Err("Volume must be a number".into());
                }
                self.track_mut(track)?.volume = volume.clamp(0.0, 1.0);
            }
            Command::SetMuted { track, muted } => self.track_mut(track)?.muted = muted,
            Command::SetSolo { track, solo } => self.track_mut(track)?.solo = solo,
            Command::SetPan { track, pan } => {
                if !pan.is_finite() {
                    return Err("Pan must be a number".into());
                }
                self.track_mut(track)?.pan = pan.clamp(-1.0, 1.0);
            }
            Command::SetTune { track, semitones } => self.track_mut(track)?.tune = semitones.clamp(-24, 24),
            Command::RenameTrack { track, name } => {
                let name = name.trim();
                if name.is_empty() || name.chars().count() > MAX_NAME {
                    return Err(format!("A track name needs 1 to {MAX_NAME} characters"));
                }
                self.track_mut(track)?.name = name.to_string();
            }
            Command::DuplicateTrack { track } => {
                self.check_room_for_track()?;
                let index = self
                    .tracks
                    .iter()
                    .position(|t| t.id == track)
                    .ok_or_else(|| format!("There is no track with id {track}"))?;
                let mut copy = self.tracks[index].clone();
                copy.id = self.take_id();
                copy.solo = false;
                // Notes are things with ids of their own, so the copies get fresh ones.
                if let Source::Synth { notes, .. } = &mut copy.source {
                    for note in notes.iter_mut().flatten() {
                        note.id = self.next_id;
                        self.next_id += 1;
                    }
                }
                self.tracks.insert(index + 1, copy);
            }
            Command::MoveTrack { track, to } => {
                let from = self
                    .tracks
                    .iter()
                    .position(|t| t.id == track)
                    .ok_or_else(|| format!("There is no track with id {track}"))?;
                if to >= self.tracks.len() {
                    return Err(format!("Position {to} is past the end of the track list"));
                }
                let moved = self.tracks.remove(from);
                self.tracks.insert(to, moved);
            }
            Command::SetMix { mix } => {
                if !mix.is_finite() {
                    return Err("Echo and reverb settings must be numbers".into());
                }
                self.mix = mix.clamped();
            }
            Command::SetFx { track, fx } => {
                if !fx.is_finite() {
                    return Err("Effect amounts must be numbers".into());
                }
                self.track_mut(track)?.fx = fx.clamped();
            }
            Command::SetEffectAmount { track, amount } => {
                if !amount.is_finite() {
                    return Err("The effect amount must be a number".into());
                }
                self.track_mut(track)?.effect_amount = amount.clamp(0.0, 1.0);
            }
            Command::SetWobble { track, wobble } => {
                if !wobble.depth.is_finite() {
                    return Err("The wobble amount must be a number".into());
                }
                self.track_mut(track)?.wobble = wobble.clamped();
            }
            Command::SetSweeps { track, sweeps } => {
                self.track_mut(track)?.sweeps = checked_sweeps(sweeps)?;
            }
            Command::AddTrack { sound } => {
                self.check_room_for_track()?;
                let steps = (0..PATTERNS).map(|p| vec![step::OFF; self.pattern_steps(p)]).collect();
                self.push_track(sound.label(), Source::Drum { sound, steps });
            }
            Command::AddSynth => {
                self.check_room_for_track()?;
                let notes = vec![Vec::new(); PATTERNS];
                let source = Source::Synth { synth: SynthParams::default(), notes, plugin: None };
                self.push_track("Synth", source);
            }
            Command::RemoveTrack { track } => {
                self.track_mut(track)?;
                self.tracks.retain(|t| t.id != track);
            }
            Command::AddNote { track, pattern, pitch, start, length } => {
                check_pattern(pattern)?;
                let length = fit_note(pitch, start, length, self.pattern_steps(pattern))?;
                if self.notes_mut(track, pattern)?.len() >= MAX_NOTES {
                    return Err(format!("A pattern can hold at most {MAX_NOTES} notes per track for now"));
                }
                let id = self.take_id();
                let note = Note { id, pitch, start, length, velocity: DEFAULT_VELOCITY };
                self.notes_mut(track, pattern)?.push(note);
            }
            Command::MoveNote { track, pattern, note, pitch, start, length } => {
                check_pattern(pattern)?;
                let length = fit_note(pitch, start, length, self.pattern_steps(pattern))?;
                let target = self
                    .notes_mut(track, pattern)?
                    .iter_mut()
                    .find(|n| n.id == note)
                    .ok_or_else(|| format!("There is no note with id {note}"))?;
                *target = Note { id: note, pitch, start, length, velocity: target.velocity };
            }
            Command::SetVelocity { track, pattern, note, velocity } => {
                if !velocity.is_finite() {
                    return Err("Loudness must be a number".into());
                }
                let target = self
                    .notes_mut(track, pattern)?
                    .iter_mut()
                    .find(|n| n.id == note)
                    .ok_or_else(|| format!("There is no note with id {note}"))?;
                target.velocity = velocity.clamp(0.0, 1.0);
            }
            Command::RemoveNote { track, pattern, note } => {
                let notes = self.notes_mut(track, pattern)?;
                if !notes.iter().any(|n| n.id == note) {
                    return Err(format!("There is no note with id {note}"));
                }
                notes.retain(|n| n.id != note);
            }
            Command::SetSynth { track, synth } => {
                if !synth.is_finite() {
                    return Err("Synth settings must be numbers".into());
                }
                match &mut self.track_mut(track)?.source {
                    Source::Synth { synth: current, .. } => *current = synth.clamped(),
                    Source::Drum { .. } => return Err("That track is not a synth".into()),
                }
            }
            Command::SetPlugin { track, plugin } => {
                if plugin.as_ref().is_some_and(|p| !p.fits() || p.path.is_empty()) {
                    return Err("That plugin cannot be used (its details are missing or too long)".into());
                }
                match &mut self.track_mut(track)?.source {
                    Source::Synth { plugin: current, .. } => *current = plugin,
                    Source::Drum { .. } => {
                        return Err("Plugins play notes, so they go on a synth track, not a drum track".into())
                    }
                }
            }
            Command::SetEffect { track, plugin } => {
                if plugin.as_ref().is_some_and(|p| !p.fits() || p.path.is_empty()) {
                    return Err("That plugin cannot be used (its details are missing or too long)".into());
                }
                self.track_mut(track)?.effect = plugin;
            }
            Command::SetPatternBars { pattern, bars } => {
                check_pattern(pattern)?;
                if !valid_pattern_bars(bars) {
                    return Err("A pattern can be 1, 2 or 4 bars long".into());
                }
                let old = self.pattern_steps(pattern);
                let new = STEPS * bars as usize;
                let mut next_id = self.next_id;
                for t in &mut self.tracks {
                    match &mut t.source {
                        Source::Drum { steps, .. } => {
                            // Longer: the existing bars repeat. Shorter: the end is cut off.
                            let row = &mut steps[pattern];
                            *row = (0..new).map(|i| row[i % old]).collect();
                        }
                        Source::Synth { notes, .. } => {
                            let list = &mut notes[pattern];
                            list.retain(|n| n.start < new);
                            for note in list.iter_mut() {
                                note.length = note.length.min(new - note.start);
                            }
                            let original = list.clone();
                            'copies: for repeat in 1..new.div_ceil(old) {
                                for note in &original {
                                    if list.len() >= MAX_NOTES {
                                        break 'copies;
                                    }
                                    let start = note.start + repeat * old;
                                    let length = note.length.min(new - start);
                                    list.push(Note { id: next_id, start, length, ..note.clone() });
                                    next_id += 1;
                                }
                            }
                        }
                    }
                }
                self.next_id = next_id;
                self.pattern_bars[pattern] = bars;
            }
            Command::ClearPattern { pattern } => {
                check_pattern(pattern)?;
                for t in &mut self.tracks {
                    match &mut t.source {
                        Source::Drum { steps, .. } => steps[pattern].fill(step::OFF),
                        Source::Synth { notes, .. } => notes[pattern].clear(),
                    }
                }
            }
            Command::CopyPattern { from, to } => {
                check_pattern(from)?;
                check_pattern(to)?;
                if from != to {
                    self.pattern_bars[to] = self.pattern_bars[from];
                    let mut next_id = self.next_id;
                    for t in &mut self.tracks {
                        match &mut t.source {
                            Source::Drum { steps, .. } => steps[to] = steps[from].clone(),
                            Source::Synth { notes, .. } => {
                                // Copies get fresh ids so every note stays unique.
                                let mut copy = notes[from].clone();
                                for note in &mut copy {
                                    note.id = next_id;
                                    next_id += 1;
                                }
                                notes[to] = copy;
                            }
                        }
                    }
                    self.next_id = next_id;
                }
            }
            Command::SetCell { track, bar, pattern } => {
                check_cell(bar, pattern)?;
                self.track_mut(track)?.song[bar] = pattern;
            }
            Command::SetBar { bar, pattern } => {
                check_cell(bar, pattern)?;
                for t in &mut self.tracks {
                    t.song[bar] = pattern;
                }
            }
            Command::ClearSong => {
                for t in &mut self.tracks {
                    t.song.fill(None);
                }
            }
            Command::SetSteps { track, pattern, steps } => {
                let hits: Vec<u8> = steps.chars().map(step::from_char).collect();
                check_pattern(pattern)?;
                let wanted = self.pattern_steps(pattern);
                if hits.len() != wanted {
                    return Err(format!(
                        "`steps` must be exactly {wanted} characters for this pattern (16 per bar), like \"x...x...x...x...\"; it has {}",
                        hits.len()
                    ));
                }
                *self.steps_mut(track, pattern)? = hits;
            }
            Command::SetNotes { track, pattern, notes } => {
                if notes.len() > MAX_NOTES {
                    return Err(format!("A pattern can hold at most {MAX_NOTES} notes per track for now"));
                }
                self.notes_mut(track, pattern)?; // check the target before using up ids
                let limit = self.pattern_steps(pattern);
                let mut list = Vec::with_capacity(notes.len());
                for spec in &notes {
                    let length = fit_note(spec.pitch, spec.start, spec.length, limit)?;
                    if !spec.velocity.is_finite() {
                        return Err("Loudness must be a number".into());
                    }
                    let velocity = spec.velocity.clamp(0.0, 1.0);
                    list.push(Note { id: 0, pitch: spec.pitch, start: spec.start, length, velocity });
                }
                for note in &mut list {
                    note.id = self.take_id();
                }
                *self.notes_mut(track, pattern)? = list;
            }
            Command::SetSongRow { track, bar, patterns } => {
                let mut cells = Vec::new();
                for c in patterns.chars() {
                    cells.push(match c.to_ascii_uppercase() {
                        '.' | '-' | ' ' => None,
                        letter @ 'A'..='H' => Some(letter as usize - 'A' as usize),
                        other => return Err(format!("`{other}` is not a pattern; use A to H, or . for silence")),
                    });
                }
                if bar + cells.len() > SONG_BARS {
                    return Err(format!("That runs past the end of the {SONG_BARS}-bar song"));
                }
                let row = &mut self.track_mut(track)?.song;
                row[bar..bar + cells.len()].copy_from_slice(&cells);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps of pattern A on the track at `index`.
    fn steps(p: &Project, index: usize) -> &Vec<u8> {
        steps_in(p, index, 0)
    }

    fn steps_in(p: &Project, index: usize, pattern: usize) -> &Vec<u8> {
        match &p.tracks[index].source {
            Source::Drum { steps, .. } => &steps[pattern],
            _ => panic!("not a drum track"),
        }
    }

    /// Notes of pattern A on the track at `index`.
    fn notes(p: &Project, index: usize) -> &Vec<Note> {
        notes_in(p, index, 0)
    }

    fn notes_in(p: &Project, index: usize, pattern: usize) -> &Vec<Note> {
        match &p.tracks[index].source {
            Source::Synth { notes, .. } => &notes[pattern],
            _ => panic!("not a synth track"),
        }
    }

    #[test]
    fn patterns_are_independent_and_can_be_copied() {
        let mut p = Project::starter();
        let kick = p.tracks[0].id;
        assert!(steps_in(&p, 0, 1).iter().all(|s| *s == 0), "pattern B starts empty");

        p.apply(Command::CopyPattern { from: 0, to: 1 }).unwrap();
        assert_eq!(steps_in(&p, 0, 1), steps_in(&p, 0, 0));
        let (a, b) = (notes_in(&p, 4, 0), notes_in(&p, 4, 1));
        assert_eq!(a.len(), b.len());
        assert!(a.iter().zip(b).all(|(x, y)| x.pitch == y.pitch && x.id != y.id));

        p.apply(Command::SetStep { track: kick, pattern: 1, step: 1, on: true }).unwrap();
        assert_eq!(steps_in(&p, 0, 0)[1], 0, "editing B leaves A alone");

        p.apply(Command::ClearPattern { pattern: 1 }).unwrap();
        assert!(steps_in(&p, 0, 1).iter().all(|s| *s == 0));
        assert!(notes_in(&p, 4, 1).is_empty());
        assert_eq!(steps_in(&p, 0, 0)[0], 1, "clearing B leaves A alone");
    }

    #[test]
    fn whole_patterns_and_rows_can_be_written_at_once() {
        let mut p = Project::blank();
        let (kick, synth) = (p.tracks[0].id, p.tracks[4].id);

        p.apply(Command::SetSteps { track: kick, pattern: 2, steps: "x...X..oo.2.3.4?".into() }).unwrap();
        assert_eq!(steps_in(&p, 0, 2), &[1, 0, 0, 0, 2, 0, 0, 3, 3, 0, 4, 0, 5, 0, 6, 0]);
        let text: String = steps_in(&p, 0, 2).iter().map(|k| step::to_char(*k)).collect();
        assert_eq!(text, "x...X..oo.2.3.4.");

        p.apply(Command::SetStepKind { track: kick, pattern: 2, step: 1, kind: step::TRIPLE }).unwrap();
        assert_eq!(steps_in(&p, 0, 2)[1], 5);
        assert!(p.apply(Command::SetStepKind { track: kick, pattern: 2, step: 1, kind: 7 }).is_err());
        assert!(p.apply(Command::SetStepKind { track: synth, pattern: 2, step: 1, kind: 1 }).is_err());

        p.apply(Command::SetSwing { swing: 0.5 }).unwrap();
        assert_eq!(p.swing, 0.5);
        p.apply(Command::SetSwing { swing: 4.0 }).unwrap();
        assert_eq!(p.swing, 1.0);
        assert!(p.apply(Command::SetSwing { swing: f32::NAN }).is_err());
        p.apply(Command::SetSwing { swing: 0.0 }).unwrap();

        let notes = vec![
            NoteSpec { pitch: 60, start: 0, length: 4, velocity: 0.8 },
            NoteSpec { pitch: 64, start: 14, length: 9, velocity: 7.0 },
        ];
        p.apply(Command::SetNotes { track: synth, pattern: 1, notes: notes.clone() }).unwrap();
        p.apply(Command::SetNotes { track: synth, pattern: 1, notes }).unwrap(); // replaces, not appends
        let written = notes_in(&p, 4, 1);
        assert_eq!(written.len(), 2);
        assert_eq!((written[1].pitch, written[1].start, written[1].length), (64, 14, 2));
        assert_eq!((written[0].velocity, written[1].velocity), (0.8, 1.0), "loudness is kept in range");
        assert_ne!(written[0].id, written[1].id);

        p.apply(Command::SetSongRow { track: kick, bar: 2, patterns: "AAc.h".into() }).unwrap();
        assert_eq!(p.tracks[0].song[..8], [None, None, Some(0), Some(0), Some(2), None, Some(7), None]);
        assert_eq!(p.song_bars(), 7);

        let before = p.clone();
        let bad = [
            Command::SetSteps { track: kick, pattern: 0, steps: "x...".into() },
            Command::SetSteps { track: synth, pattern: 0, steps: "x...x...x...x...".into() },
            Command::SetNotes { track: kick, pattern: 0, notes: vec![] },
            Command::SetNotes { track: synth, pattern: 0, notes: vec![NoteSpec { pitch: 0, start: 0, length: 1, velocity: 0.8 }] },
            Command::SetSongRow { track: kick, bar: 0, patterns: "AZ".into() },
            Command::SetSongRow { track: kick, bar: SONG_BARS - 1, patterns: "AA".into() },
        ];
        for command in bad {
            assert!(p.apply(command.clone()).is_err(), "{command:?} should fail");
            assert_eq!(p, before, "{command:?} changed the project");
        }
    }

    #[test]
    fn patterns_can_be_one_two_or_four_bars() {
        let mut p = Project::starter();
        let (kick, synth) = (p.tracks[0].id, p.tracks[4].id);
        let melody = notes_in(&p, 4, 0).len();

        // Growing repeats what is there.
        p.apply(Command::SetPatternBars { pattern: 0, bars: 4 }).unwrap();
        assert_eq!(p.pattern_steps(0), 64);
        assert_eq!(p.pattern_steps(1), 16, "other patterns keep their length");
        let text: String = steps_in(&p, 0, 0).iter().map(|k| step::to_char(*k)).collect();
        assert_eq!(text, "x...x...x...x...".repeat(4));
        let notes = notes_in(&p, 4, 0);
        assert_eq!(notes.len(), melody * 4);
        assert_eq!(notes[melody].start, notes[0].start + 16);
        let mut ids: Vec<u32> = notes.iter().map(|n| n.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), melody * 4, "copied notes get their own ids");

        // The later bars can now be edited on their own.
        p.apply(Command::SetStep { track: kick, pattern: 0, step: 63, on: true }).unwrap();
        p.apply(Command::AddNote { track: synth, pattern: 0, pitch: 60, start: 62, length: 9 }).unwrap();
        assert_eq!(notes_in(&p, 4, 0).last().unwrap().length, 2, "notes end with the pattern");
        assert!(p.apply(Command::SetStep { track: kick, pattern: 0, step: 64, on: true }).is_err());
        assert!(p.apply(Command::SetStep { track: kick, pattern: 1, step: 16, on: true }).is_err());
        assert!(p.apply(Command::SetSteps { track: kick, pattern: 0, steps: "x...x...x...x...".into() }).is_err());
        p.apply(Command::SetSteps { track: kick, pattern: 0, steps: "x.......".repeat(8) }).unwrap();

        // A copy takes the length with it.
        p.apply(Command::CopyPattern { from: 0, to: 2 }).unwrap();
        assert_eq!(p.pattern_steps(2), 64);

        // Shrinking cuts off the end.
        p.apply(Command::SetPatternBars { pattern: 0, bars: 2 }).unwrap();
        assert_eq!(steps_in(&p, 0, 0).len(), 32);
        assert!(notes_in(&p, 4, 0).iter().all(|n| n.start + n.length <= 32));
        assert_eq!(notes_in(&p, 4, 0).len(), melody * 2);

        let before = p.clone();
        for bars in [0, 3, 5, 8] {
            assert!(p.apply(Command::SetPatternBars { pattern: 0, bars }).is_err());
        }
        assert!(p.apply(Command::SetPatternBars { pattern: PATTERNS, bars: 2 }).is_err());
        assert_eq!(p, before);

        // The result is a valid song file.
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Project>(&json).unwrap().validated().unwrap(), p);
    }

    #[test]
    fn a_plugin_can_take_over_a_synth_track() {
        let mut p = Project::starter();
        let (kick, synth) = (p.tracks[0].id, p.tracks[4].id);
        let melody = notes_in(&p, 4, 0).clone();
        let slot = PluginSlot {
            path: "/Library/Audio/Plug-Ins/VST3/Surge XT.vst3".into(),
            name: "Surge XT".into(),
            vendor: "Surge Synth Team".into(),
            state: String::new(),
        };
        p.apply(Command::SetPlugin { track: synth, plugin: Some(slot.clone()) }).unwrap();
        assert_eq!(notes_in(&p, 4, 0), &melody, "the notes stay");

        // Its settings are stored without being an edit of their own.
        assert!(p.set_plugin_state(synth, false, "AAEC".into()));
        assert!(!p.set_plugin_state(synth, false, "AAEC".into()), "no change the second time");
        assert!(!p.set_plugin_state(kick, false, "AAEC".into()), "drum tracks have no instrument plugin");
        assert!(!p.set_plugin_state(kick, true, "AAEC".into()), "and this one has no effect plugin yet");

        // An effect plugin can go on any track, drums included, next to an instrument plugin.
        let delay = PluginSlot { name: "Surge XT Effects".into(), ..slot.clone() };
        p.apply(Command::SetEffect { track: kick, plugin: Some(delay.clone()) }).unwrap();
        p.apply(Command::SetEffect { track: synth, plugin: Some(delay.clone()) }).unwrap();
        assert!(p.set_plugin_state(kick, true, "ZZZZ".into()));
        assert!(p.set_plugin_state(synth, true, "YYYY".into()));
        assert_eq!(p.tracks[0].effect.as_ref().unwrap().state, "ZZZZ");
        match &p.tracks[4].source {
            Source::Synth { plugin: Some(instrument), .. } => assert_eq!(instrument.state, "AAEC", "kept apart"),
            _ => unreachable!(),
        }
        p.apply(Command::SetEffect { track: kick, plugin: None }).unwrap();
        assert!(p.tracks[0].effect.is_none());
        assert!(p.apply(Command::SetEffect { track: 999, plugin: Some(delay.clone()) }).is_err());
        let nameless = PluginSlot { path: String::new(), ..delay };
        assert!(p.apply(Command::SetEffect { track: kick, plugin: Some(nameless) }).is_err());

        // It survives a save and load, and older files without the field still load.
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("Surge XT") && json.contains("AAEC"));
        assert_eq!(serde_json::from_str::<Project>(&json).unwrap().validated().unwrap(), p);
        let plain = serde_json::to_string(&Project::starter()).unwrap();
        assert!(!plain.contains("plugin") && !plain.contains("effect"));
        p.apply(Command::SetEffect { track: synth, plugin: None }).unwrap();

        // Going back to the built-in synth.
        p.apply(Command::SetPlugin { track: synth, plugin: None }).unwrap();
        assert!(!serde_json::to_string(&p).unwrap().contains("Surge XT"));

        let before = p.clone();
        let empty = PluginSlot { path: String::new(), ..slot.clone() };
        let huge = PluginSlot { path: "x".repeat(5000), ..slot.clone() };
        for (track, plugin) in [(kick, slot.clone()), (synth, empty), (synth, huge), (999, slot)] {
            assert!(p.apply(Command::SetPlugin { track, plugin: Some(plugin) }).is_err());
        }
        assert_eq!(p, before);
        let parsed: Command = serde_json::from_str(r#"{"type":"set_plugin","track":5}"#).unwrap();
        assert_eq!(parsed, Command::SetPlugin { track: 5, plugin: None });
    }

    #[test]
    fn tracks_can_be_renamed_copied_moved_panned_tuned_and_soloed() {
        let mut p = Project::starter();
        let (kick, synth) = (p.tracks[0].id, p.tracks[4].id);
        p.apply(Command::RenameTrack { track: kick, name: "  Boom  ".into() }).unwrap();
        assert_eq!(p.tracks[0].name, "Boom");
        p.apply(Command::SetPan { track: kick, pan: -3.0 }).unwrap();
        p.apply(Command::SetTune { track: kick, semitones: 99 }).unwrap();
        p.apply(Command::SetSolo { track: kick, solo: true }).unwrap();
        assert_eq!((p.tracks[0].pan, p.tracks[0].tune, p.tracks[0].solo), (-1.0, 24, true));

        // A copy lands right below, with everything but the solo, and its own ids.
        p.apply(Command::DuplicateTrack { track: synth }).unwrap();
        p.apply(Command::DuplicateTrack { track: kick }).unwrap();
        assert_eq!(p.tracks.len(), 7);
        let copy = &p.tracks[1];
        assert_eq!((copy.name.as_str(), copy.pan, copy.solo), ("Boom", -1.0, false));
        assert_eq!(steps_in(&p, 1, 0), steps_in(&p, 0, 0));
        assert_eq!(copy.song, p.tracks[0].song);
        let (a, b) = (notes_in(&p, 5, 0), notes_in(&p, 6, 0));
        assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.pitch == y.pitch && x.id != y.id));
        let mut ids: Vec<u32> = p.tracks.iter().map(|t| t.id).chain(a.iter().chain(b).map(|n| n.id)).collect();
        let total = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), total, "every id is unique");

        // Moving changes the order and nothing else.
        let order = |p: &Project| p.tracks.iter().map(|t| t.id).collect::<Vec<_>>();
        let before = order(&p);
        p.apply(Command::MoveTrack { track: before[0], to: 3 }).unwrap();
        assert_eq!(order(&p), [before[1], before[2], before[3], before[0], before[4], before[5], before[6]]);
        p.apply(Command::MoveTrack { track: before[0], to: 0 }).unwrap();
        assert_eq!(order(&p), before);

        // The shared echo and reverb.
        p.apply(Command::SetMix { mix: Mix { echo_steps: 40, echo_feedback: 2.0, reverb_size: -1.0, pump_speed: 7.0, ..Mix::default() } }).unwrap();
        assert_eq!(p.mix, Mix { echo_steps: 8, echo_feedback: 0.9, reverb_size: 0.0, pump_speed: 1.0, ..Mix::default() });

        let snapshot = p.clone();
        let bad = [
            Command::RenameTrack { track: kick, name: "   ".into() },
            Command::RenameTrack { track: kick, name: "x".repeat(41) },
            Command::RenameTrack { track: 999, name: "ok".into() },
            Command::SetPan { track: kick, pan: f32::NAN },
            Command::SetPan { track: 999, pan: 0.0 },
            Command::DuplicateTrack { track: 999 },
            Command::MoveTrack { track: kick, to: 7 },
            Command::MoveTrack { track: 999, to: 0 },
            Command::SetMix { mix: Mix { echo_feedback: f32::NAN, ..Mix::default() } },
        ];
        for command in bad {
            assert!(p.apply(command.clone()).is_err(), "{command:?} should fail");
            assert_eq!(p, snapshot, "{command:?} changed the project");
        }
        // It is still a valid song file, and older files without these fields load with them off.
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Project>(&json).unwrap().validated().unwrap(), p);
        let mut old = serde_json::to_value(Project::starter()).unwrap();
        old.as_object_mut().unwrap().remove("mix");
        for track in old["tracks"].as_array_mut().unwrap() {
            for field in ["pan", "solo", "tune"] {
                track.as_object_mut().unwrap().remove(field);
            }
        }
        assert_eq!(serde_json::from_value::<Project>(old).unwrap(), Project::starter());
    }

    #[test]
    fn song_grid_can_be_painted() {
        let mut p = Project::starter();
        assert_eq!(p.song_bars(), 8);
        let kick = p.tracks[0].id;

        p.apply(Command::SetCell { track: kick, bar: 11, pattern: Some(2) }).unwrap();
        assert_eq!(p.tracks[0].song[11], Some(2));
        assert_eq!(p.song_bars(), 12);

        p.apply(Command::SetBar { bar: 20, pattern: Some(1) }).unwrap();
        assert!(p.tracks.iter().all(|t| t.song[20] == Some(1)));
        p.apply(Command::SetBar { bar: 20, pattern: None }).unwrap();
        assert_eq!(p.song_bars(), 12);

        p.apply(Command::ClearSong).unwrap();
        assert_eq!(p.song_bars(), 0);
    }

    #[test]
    fn commands_edit_the_project() {
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
        let id = p.tracks[0].id;
        p.apply(Command::SetStep { track: id, pattern: 0, step: 4, on: true }).unwrap();
        assert_eq!(steps(&p, 0)[4], 1);
        p.apply(Command::SetBpm { bpm: 999.0 }).unwrap();
        assert_eq!(p.bpm, MAX_BPM);
        p.apply(Command::SetVolume { track: id, volume: -1.0 }).unwrap();
        assert_eq!(p.tracks[0].volume, 0.0);
        p.apply(Command::ClearPattern { pattern: 0 }).unwrap();
        assert!(steps(&p, 0).iter().all(|s| *s == 0));
        p.apply(Command::RemoveTrack { track: id }).unwrap();
        assert!(p.tracks.is_empty());
    }

    #[test]
    fn notes_can_be_added_moved_and_removed() {
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::AddNote { track, pattern: 0, pitch: 60, start: 14, length: 8 }).unwrap();
        let note = notes(&p, 0)[0].clone();
        assert_eq!((note.pitch, note.start, note.length), (60, 14, 2), "length is cut to fit");

        p.apply(Command::MoveNote { track, pattern: 0, note: note.id, pitch: 64, start: 0, length: 4 })
            .unwrap();
        assert_eq!(notes(&p, 0)[0], Note { id: note.id, pitch: 64, start: 0, length: 4, velocity: 0.8 });

        // Loudness can be changed, and moving a note keeps it.
        p.apply(Command::SetVelocity { track, pattern: 0, note: note.id, velocity: 0.3 }).unwrap();
        p.apply(Command::MoveNote { track, pattern: 0, note: note.id, pitch: 62, start: 2, length: 1 })
            .unwrap();
        assert_eq!(notes(&p, 0)[0].velocity, 0.3);
        p.apply(Command::SetVelocity { track, pattern: 0, note: note.id, velocity: 9.0 }).unwrap();
        assert_eq!(notes(&p, 0)[0].velocity, 1.0);
        assert!(p.apply(Command::SetVelocity { track, pattern: 0, note: 999, velocity: 0.5 }).is_err());
        assert!(p.apply(Command::SetVelocity { track, pattern: 0, note: note.id, velocity: f32::NAN }).is_err());

        p.apply(Command::RemoveNote { track, pattern: 0, note: note.id }).unwrap();
        assert!(notes(&p, 0).is_empty());
    }

    #[test]
    fn synth_settings_are_clamped() {
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let track = p.tracks[0].id;
        let synth = SynthParams {
            wave: Wave::Square,
            brightness: 7.0,
            attack: -1.0,
            release: 0.5,
            thickness: 2.0,
            pluck: 0.25,
            octave: 9,
            glide: 0.5,
            resonance: 3.0,
            bite: -2.0,
            ..SynthParams::default()
        };
        p.apply(Command::SetSynth { track, synth }).unwrap();
        let expected = SynthParams {
            wave: Wave::Square,
            brightness: 1.0,
            attack: 0.0,
            release: 0.5,
            thickness: 1.0,
            pluck: 0.25,
            octave: 2,
            glide: 0.5,
            resonance: 1.0,
            bite: 0.0,
            ..SynthParams::default()
        };
        match &p.tracks[0].source {
            Source::Synth { synth, .. } => assert_eq!(*synth, expected),
            _ => unreachable!(),
        }

        p.apply(Command::SetFx { track, fx: Fx { drive: 0.5, echo: 3.0, reverb: -1.0, pump: 0.4, bass: -5.0, treble: 0.5, chorus: 2.0, ..Fx::default() } }).unwrap();
        assert_eq!(p.tracks[0].fx, Fx { drive: 0.5, echo: 1.0, reverb: 0.0, pump: 0.4, bass: -1.0, treble: 0.5, chorus: 1.0, ..Fx::default() });
        assert!(p.apply(Command::SetFx { track, fx: Fx { drive: f32::NAN, ..Fx::default() } }).is_err());
        assert!(p.apply(Command::SetFx { track: 999, fx: Fx::default() }).is_err());
    }

    #[test]
    fn older_songs_and_short_commands_still_load() {
        // Before effects and the extra synth knobs existed, these fields were absent.
        let synth: SynthParams =
            serde_json::from_str(r#"{"wave":"saw","brightness":0.6,"attack":0.05,"release":0.3}"#).unwrap();
        assert_eq!(synth, SynthParams::default());

        let mut json = serde_json::to_value(Project::starter()).unwrap();
        for track in json["tracks"].as_array_mut().unwrap() {
            track.as_object_mut().unwrap().remove("fx");
        }
        // Drum steps used to be true/false, there was no swing, and every pattern was one bar.
        json.as_object_mut().unwrap().remove("swing");
        json.as_object_mut().unwrap().remove("pattern_bars");
        for track in json["tracks"].as_array_mut().unwrap() {
            if let Some(rows) = track["source"].get_mut("steps") {
                for cell in rows.as_array_mut().unwrap().iter_mut().flat_map(|r| r.as_array_mut().unwrap()) {
                    *cell = (cell.as_u64() == Some(1)).into();
                }
            }
        }
        // Notes used to have no loudness of their own.
        for note in json["tracks"][4]["source"]["notes"][0].as_array_mut().unwrap() {
            note.as_object_mut().unwrap().remove("velocity");
        }
        let project: Project = serde_json::from_value(json).unwrap();
        assert_eq!(project, Project::starter());
    }

    #[test]
    fn bad_commands_are_rejected_without_changes() {
        let mut p = Project::starter();
        let before = p.clone();
        let drum = p.tracks[0].id;
        let synth = p.tracks.last().unwrap().id;
        let bad = [
            Command::SetStep { track: 999, pattern: 0, step: 0, on: true },
            Command::SetStep { track: drum, pattern: 0, step: STEPS, on: true },
            Command::SetStep { track: drum, pattern: PATTERNS, step: 0, on: true },
            Command::SetStep { track: synth, pattern: 0, step: 0, on: true },
            Command::ClearPattern { pattern: PATTERNS },
            Command::CopyPattern { from: 0, to: PATTERNS },
            Command::SetCell { track: drum, bar: SONG_BARS, pattern: Some(0) },
            Command::SetCell { track: drum, bar: 0, pattern: Some(PATTERNS) },
            Command::SetCell { track: 999, bar: 0, pattern: None },
            Command::SetBar { bar: SONG_BARS, pattern: None },
            Command::SetBpm { bpm: f32::NAN },
            Command::SetScale { root: 12, scale: Scale::Major },
            Command::AddNote { track: drum, pattern: 0, pitch: 60, start: 0, length: 1 },
            Command::AddNote { track: synth, pattern: 0, pitch: 200, start: 0, length: 1 },
            Command::AddNote { track: synth, pattern: 0, pitch: 60, start: STEPS, length: 1 },
            Command::AddNote { track: synth, pattern: 0, pitch: 60, start: 0, length: 0 },
            Command::MoveNote { track: synth, pattern: 0, note: 999, pitch: 60, start: 0, length: 1 },
            Command::RemoveNote { track: synth, pattern: 0, note: 999 },
            Command::SetSynth { track: drum, synth: SynthParams::default() },
        ];
        for command in bad {
            assert!(p.apply(command.clone()).is_err(), "{command:?} should fail");
            assert_eq!(p, before, "{command:?} changed the project");
        }
    }

    #[test]
    fn limits_are_enforced() {
        let mut p = Project::empty();
        for _ in 0..MAX_TRACKS {
            p.apply(Command::AddSynth).unwrap();
        }
        assert!(p.apply(Command::AddTrack { sound: Sound::Tom }).is_err());
        assert!(p.apply(Command::AddSynth).is_err());

        let track = p.tracks[0].id;
        for _ in 0..MAX_NOTES {
            p.apply(Command::AddNote { track, pattern: 0, pitch: 60, start: 0, length: 1 }).unwrap();
        }
        assert!(p.apply(Command::AddNote { track, pattern: 0, pitch: 60, start: 0, length: 1 }).is_err());
        // The limit is per pattern, so another pattern still has room.
        p.apply(Command::AddNote { track, pattern: 1, pitch: 60, start: 0, length: 1 }).unwrap();
    }

    #[test]
    fn commands_parse_from_json() {
        let parse = |s: &str| serde_json::from_str::<Command>(s).unwrap();
        assert_eq!(
            parse(r#"{"type":"set_step","track":1,"pattern":2,"step":3,"on":true}"#),
            Command::SetStep { track: 1, pattern: 2, step: 3, on: true }
        );
        assert_eq!(
            parse(r#"{"type":"set_cell","track":1,"bar":4,"pattern":null}"#),
            Command::SetCell { track: 1, bar: 4, pattern: None }
        );
        assert_eq!(
            parse(r#"{"type":"add_track","sound":"hat_closed"}"#),
            Command::AddTrack { sound: Sound::HatClosed }
        );
        assert_eq!(parse(r#"{"type":"add_synth"}"#), Command::AddSynth);
        assert_eq!(
            parse(r#"{"type":"set_scale","root":0,"scale":"minor_pentatonic"}"#),
            Command::SetScale { root: 0, scale: Scale::MinorPentatonic }
        );
    }

    #[test]
    fn tracks_serialize_with_a_kind_tag() {
        let json = serde_json::to_value(Project::starter()).unwrap();
        assert_eq!(json["tracks"][0]["source"]["kind"], "drum");
        assert_eq!(json["tracks"][4]["source"]["kind"], "synth");
        assert_eq!(json["tracks"][4]["source"]["notes"][0][0]["pitch"], 57);
        assert_eq!(json["tracks"][0]["song"][0], 0);
        assert!(json["tracks"][4]["song"][0].is_null());
    }
}
