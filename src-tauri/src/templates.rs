//! Genre starter songs: eight bars each, built from the same commands a
//! person or an AI would use, so they double as examples of how the genres
//! are put together.

use crate::project::{
    Command, Fx, NoteSpec, Project, Scale, Sound, Source, SynthParams, Wave, Wobble, WobbleShape, WobbleTarget, PATTERNS,
};
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
pub struct Template {
    pub id: &'static str,
    pub label: &'static str,
    /// One plain sentence about what makes the genre sound the way it does.
    pub about: &'static str,
}

pub const TEMPLATES: [Template; 18] = [
    Template { id: "house", label: "House", about: "A kick on every beat, an open hat between them, and warm chords that pump." },
    Template { id: "techno", label: "Techno", about: "A hard, driving kick with a rumbling low end and a squelchy acid bass line." },
    Template { id: "trap", label: "Trap", about: "Half-speed snare, rattling hi-hat rolls and a long, sliding 808 bass." },
    Template { id: "hiphop", label: "Boom bap hip-hop", about: "A laid-back swung drum break with mellow electric piano chords." },
    Template { id: "phonk", label: "Brazilian phonk", about: "Distorted kicks, a pounding 808 and a cowbell playing the melody." },
    Template { id: "pop", label: "Pop", about: "Four bright chords, a steady backbeat and a simple tune on top." },
    Template { id: "kpop", label: "K-pop", about: "Huge layered synth chords with trap hats, snaps and a bell hook." },
    Template { id: "rock", label: "Rock", about: "Driving drums with a crash, chugging distorted power chords and bass." },
    Template { id: "dnb", label: "Drum & bass", about: "Very fast broken drums over a deep, growling bass and floating pads." },
    Template { id: "lofi", label: "Lo-fi", about: "Slow, swung, soft drums under dusty jazz chords." },
    Template { id: "reggaeton", label: "Reggaeton", about: "The dembow beat: a steady kick with a snare that skips around it, and a bouncing bass." },
    Template { id: "drill", label: "Drill", about: "Dark and cold: skittering hats, hard snares and an 808 that slides between notes." },
    Template { id: "synthwave", label: "Synthwave", about: "An 80s film soundtrack: a pulsing bass, huge echoing snare and glowing synth chords." },
    Template { id: "garage", label: "UK garage", about: "A skipping two-step beat with shuffled hats, organ bass and chopped chords." },
    Template { id: "afrobeats", label: "Afrobeats", about: "A rolling, sunny groove of shakers, rim clicks and congas with a bright, simple tune." },
    Template { id: "trance", label: "Trance", about: "A fast four-on-the-floor kick, bass on the off-beats and a wall of wide, pumping chords." },
    Template { id: "dubstep", label: "Dubstep", about: "Half-speed drums with lots of space, a deep sub and a growling bass that wobbles." },
    Template { id: "disco", label: "Disco", about: "A kick on every beat, hi-hats in between, a bass that jumps octaves and bright chord stabs." },
];

/// A note as (pitch, start step, length in steps, loudness).
type N = (u8, usize, usize, f32);

/// Every note of `pitches` at once.
fn chord(pitches: &[u8], start: usize, length: usize, loudness: f32) -> Vec<N> {
    pitches.iter().map(|p| (*p, start, length, loudness)).collect()
}

/// The same chord struck at several steps.
fn stabs(pitches: &[u8], starts: &[usize], length: usize, loudness: f32) -> Vec<N> {
    starts.iter().flat_map(|s| chord(pitches, *s, length, loudness)).collect()
}

fn fx(drive: f32, echo: f32, reverb: f32, pump: f32) -> Fx {
    Fx { drive, echo, reverb, pump, ..Fx::default() }
}

const DRY: Fx = Fx {
    drive: 0.0,
    echo: 0.0,
    reverb: 0.0,
    pump: 0.0,
    crush: 0.0,
    low_cut: 0.0,
    high_cut: 0.0,
    bass: 0.0,
    treble: 0.0,
    squash: 0.0,
    chorus: 0.0,
    mid: 0.0,
    flanger: 0.0,
    phaser: 0.0,
    width: 0.0,
};

fn synth(wave: Wave, brightness: f32, attack: f32, release: f32) -> SynthParams {
    SynthParams { wave, brightness, attack, release, ..SynthParams::default() }
}

/// Builds a song of four one-bar patterns (A to D) played twice.
struct Builder {
    p: Project,
}

impl Builder {
    fn new(bpm: f32, root: u8, scale: Scale, swing: f32) -> Self {
        let mut p = Project::empty();
        p.apply(Command::SetBpm { bpm }).unwrap();
        p.apply(Command::SetScale { root, scale }).unwrap();
        p.apply(Command::SetSwing { swing }).unwrap();
        Builder { p }
    }

    /// Mix settings and the song row for the track just added. The track
    /// stays silent until bar `enter`, which is how the songs build up.
    fn finish(&mut self, name: &str, volume: f32, effects: Fx, enter: usize) -> u32 {
        let track = self.p.tracks.last().unwrap().id;
        self.p.apply(Command::SetVolume { track, volume }).unwrap();
        self.p.apply(Command::SetFx { track, fx: effects }).unwrap();
        let row: String = (0..8).map(|bar| if bar < enter { '.' } else { (b'A' + (bar % 4) as u8) as char }).collect();
        self.p.apply(Command::SetSongRow { track, bar: 0, patterns: row }).unwrap();
        self.p.tracks.last_mut().unwrap().name = name.to_string();
        track
    }

    /// A drum track playing `steps` in every bar, with `fill` in the fourth.
    fn drum(&mut self, sound: Sound, volume: f32, effects: Fx, enter: usize, steps: &str, fill: Option<&str>) {
        self.p.apply(Command::AddTrack { sound }).unwrap();
        let track = self.finish(sound.label(), volume, effects, enter);
        for pattern in 0..4 {
            let text = if pattern == 3 { fill.unwrap_or(steps) } else { steps };
            self.p.apply(Command::SetSteps { track, pattern, steps: text.into() }).unwrap();
        }
    }

    /// Keeps the last drum track's hits in the first bar of each four only
    /// (for crashes and impacts that mark the start of a phrase).
    fn only_first_bar(&mut self) {
        let track = self.p.tracks.last().unwrap().id;
        for pattern in 1..4 {
            self.p.apply(Command::SetSteps { track, pattern, steps: "................".into() }).unwrap();
        }
    }

    /// A synth track with one bar of notes for each of the four patterns.
    fn synth(&mut self, name: &str, params: SynthParams, volume: f32, effects: Fx, enter: usize, bars: [Vec<N>; 4]) {
        self.p.apply(Command::AddSynth).unwrap();
        let track = self.finish(name, volume, effects, enter);
        self.p.apply(Command::SetSynth { track, synth: params }).unwrap();
        for (pattern, bar) in bars.into_iter().enumerate() {
            let notes = bar
                .into_iter()
                .map(|(pitch, start, length, velocity)| NoteSpec { pitch, start, length, velocity })
                .collect();
            self.p.apply(Command::SetNotes { track, pattern, notes }).unwrap();
        }
    }
}

/// The same bar four times.
fn same(bar: Vec<N>) -> [Vec<N>; 4] {
    [bar.clone(), bar.clone(), bar.clone(), bar]
}

/// One bar per chord: `shape` turns a chord into that bar's notes.
fn bars<const C: usize>(chords: [[u8; C]; 4], shape: impl Fn(&[u8]) -> Vec<N>) -> [Vec<N>; 4] {
    chords.map(|c| shape(&c))
}

pub fn build(id: &str) -> Option<Project> {
    use Sound::*;
    let b = match id {
        "house" => {
            let mut b = Builder::new(124.0, 9, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, DRY, 0, "x...x...x...x...", Some("x...x...x...x.xx"));
            b.drum(HatClosed, 0.45, DRY, 0, "o.x.o.x.o.x.o.x.", None);
            b.drum(HatOpen, 0.45, fx(0.0, 0.0, 0.15, 0.0), 2, "..x...x...x...x.", None);
            b.drum(Clap, 0.7, fx(0.0, 0.0, 0.35, 0.0), 2, "....x.......x...", Some("....x.......x.x."));
            b.drum(Shaker, 0.35, DRY, 4, "xxoxxxoxxxoxxxox", None);
            let bass = SynthParams { thickness: 0.4, pluck: 0.3, octave: -1, ..synth(Wave::Saw, 0.35, 0.0, 0.15) };
            b.synth("Bass", bass, 1.0, fx(0.3, 0.0, 0.0, 0.6), 2, bars([[57], [53], [48], [55]], |c| {
                vec![(c[0], 2, 2, 0.9), (c[0], 6, 2, 0.8), (c[0], 10, 2, 0.9), (c[0], 14, 2, 0.8)]
            }));
            let keys = SynthParams { pluck: 0.4, ..synth(Wave::Epiano, 0.7, 0.0, 0.3) };
            let chords = [[57, 60, 64, 67], [53, 57, 60, 64], [55, 60, 64, 67], [55, 59, 62, 65]];
            b.synth("Chords", keys, 0.8, fx(0.15, 0.3, 0.35, 0.4), 0, bars(chords, |c| stabs(c, &[3, 6, 11], 2, 0.8)));
            b
        }
        "techno" => {
            let mut b = Builder::new(132.0, 9, Scale::Phrygian, 0.0);
            b.drum(HardKick, 1.0, fx(0.45, 0.0, 0.0, 0.0), 0, "x...x...x...x...", Some("x...x...x..x.xxx"));
            b.drum(Bass, 0.6, fx(0.7, 0.0, 0.55, 0.7), 0, "..xx..xx..xx..x.", None);
            b.drum(HatClosed, 0.45, fx(0.3, 0.0, 0.0, 0.0), 2, "x.xXx.xXx.xXx.xX", None);
            b.drum(HatOpen, 0.4, fx(0.4, 0.0, 0.2, 0.3), 4, "..x...x...x...x.", None);
            b.drum(Clap, 0.6, fx(0.3, 0.0, 0.55, 0.0), 4, "....x.......x...", None);
            b.drum(Rim, 0.5, fx(0.4, 0.6, 0.2, 0.0), 2, "...x..x..x....x.", None);
            let acid = SynthParams {
                pluck: 0.6, octave: -1, glide: 0.35, resonance: 0.8, bite: 0.7,
                ..synth(Wave::Saw, 0.25, 0.0, 0.1)
            };
            let line = vec![
                (45, 0, 1, 1.0), (45, 2, 1, 0.6), (45, 3, 2, 0.7), (57, 4, 1, 1.0), (45, 6, 1, 0.7), (46, 7, 1, 0.8),
                (45, 8, 1, 1.0), (45, 10, 2, 0.6), (48, 11, 1, 0.9), (43, 13, 1, 0.7), (45, 14, 2, 0.7), (46, 15, 1, 1.0),
            ];
            let turn = vec![
                (45, 0, 1, 1.0), (45, 2, 1, 0.6), (48, 3, 1, 0.8), (45, 4, 1, 1.0), (50, 6, 1, 0.7), (52, 7, 1, 0.8),
                (45, 8, 1, 1.0), (53, 10, 2, 0.8), (52, 11, 1, 0.7), (55, 12, 1, 1.0), (57, 13, 1, 1.0), (58, 14, 2, 1.0),
            ];
            b.synth("Acid bass", acid, 0.8, fx(0.6, 0.0, 0.0, 0.5), 2, [line.clone(), line.clone(), line, turn]);
            let drone = SynthParams { thickness: 1.0, octave: -1, ..synth(Wave::Saw, 0.25, 0.5, 0.8) };
            b.synth("Drone", drone, 0.45, fx(0.6, 0.0, 0.7, 0.8), 0, same(chord(&[45, 52], 0, 16, 0.8)));
            b
        }
        "trap" => {
            let mut b = Builder::new(140.0, 0, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, fx(0.2, 0.0, 0.0, 0.0), 0, "x.....x...x.....", Some("x.....x..xx....."));
            b.drum(TrapSnare, 0.8, fx(0.1, 0.0, 0.25, 0.0), 0, "........x.......", Some("........x.....o3"));
            b.drum(HatClosed, 0.5, DRY, 0, "x.x.x.x.x.3.x.x.", Some("x.x.x.3.x.x.4.2."));
            b.drum(HatOpen, 0.4, DRY, 4, "..............x.", None);
            b.drum(Snap, 0.5, fx(0.0, 0.3, 0.3, 0.0), 4, "....x...........", None);
            let sub = SynthParams { pluck: 0.35, octave: -1, glide: 0.4, ..synth(Wave::Sine, 1.0, 0.0, 0.25) };
            b.synth("808", sub, 0.95, fx(0.5, 0.0, 0.0, 0.0), 0, [
                vec![(48, 0, 6, 1.0), (48, 6, 4, 0.8), (51, 10, 6, 0.9)],
                vec![(48, 0, 6, 1.0), (48, 6, 4, 0.8), (46, 10, 6, 0.9)],
                vec![(44, 0, 6, 1.0), (44, 6, 4, 0.8), (46, 10, 6, 0.9)],
                vec![(43, 0, 6, 1.0), (43, 6, 3, 0.8), (55, 9, 2, 0.9), (43, 11, 5, 0.9)],
            ]);
            let bell = SynthParams { pluck: 0.8, ..synth(Wave::Bell, 0.7, 0.0, 0.4) };
            let tune = |a: u8, b: u8, c: u8| vec![(a, 0, 2, 0.9), (b, 3, 2, 0.7), (c, 6, 2, 0.8), (b, 10, 2, 0.6), (a, 12, 2, 0.7)];
            b.synth("Bells", bell, 0.4, fx(0.0, 0.45, 0.4, 0.0), 0, [tune(60, 63, 67), tune(60, 63, 65), tune(60, 63, 68), tune(59, 62, 67)]);
            b
        }
        "hiphop" => {
            let mut b = Builder::new(90.0, 2, Scale::Minor, 0.55);
            b.drum(Kick, 1.0, fx(0.15, 0.0, 0.0, 0.0), 0, "x.....x...x.....", Some("x.....x...x..x.."));
            b.drum(Snare, 0.8, fx(0.1, 0.0, 0.15, 0.0), 0, "....x.......x...", Some("....x..o....x.o."));
            b.drum(HatClosed, 0.45, DRY, 0, "x.o.x.o.x.o.x.o.", None);
            b.drum(HatOpen, 0.35, DRY, 4, "......x.......x.", None);
            let sub = SynthParams { octave: -1, ..synth(Wave::Sine, 1.0, 0.02, 0.2) };
            b.synth("Bass", sub, 0.9, fx(0.25, 0.0, 0.0, 0.0), 0, bars([[50], [46], [43], [45]], |c| {
                vec![(c[0], 0, 3, 1.0), (c[0], 6, 2, 0.7), (c[0] + 12, 10, 2, 0.6), (c[0], 12, 3, 0.8)]
            }));
            let keys = SynthParams { pluck: 0.5, ..synth(Wave::Epiano, 0.6, 0.0, 0.35) };
            let chords = [[62, 65, 69, 72], [58, 62, 65, 69], [55, 58, 62, 65], [57, 61, 64, 67]];
            b.synth("Keys", keys, 0.6, fx(0.15, 0.0, 0.3, 0.0), 0, bars(chords, |c| {
                [chord(c, 0, 5, 0.7), chord(c, 10, 4, 0.55)].concat()
            }));
            b
        }
        "phonk" => {
            let mut b = Builder::new(130.0, 9, Scale::Phrygian, 0.0);
            b.drum(HardKick, 1.0, fx(0.8, 0.0, 0.0, 0.0), 0, "x..x..x.x..x..x.", Some("x..x..x.x..x.xxx"));
            b.drum(Clap, 0.75, fx(0.3, 0.0, 0.3, 0.0), 0, "....x.......x...", None);
            b.drum(HatClosed, 0.4, fx(0.2, 0.0, 0.0, 0.0), 2, "XxxxXxxxXxxxXxxx", Some("XxxxXxxxXx3xXx4x"));
            b.drum(HatOpen, 0.4, fx(0.3, 0.0, 0.0, 0.0), 4, "..x...x...x...x.", None);
            let sub = SynthParams { pluck: 0.3, octave: -1, glide: 0.3, ..synth(Wave::Sine, 1.0, 0.0, 0.2) };
            b.synth("808", sub, 0.95, fx(0.85, 0.0, 0.0, 0.3), 0, same(vec![
                (57, 0, 3, 1.0), (57, 3, 3, 0.9), (58, 6, 2, 0.9), (57, 8, 3, 1.0), (55, 11, 3, 0.9), (53, 14, 2, 0.9),
            ]));
            let bell = SynthParams { pluck: 0.7, ..synth(Wave::Cowbell, 0.75, 0.0, 0.15) };
            let riff = vec![
                (69, 0, 1, 1.0), (69, 2, 1, 0.8), (70, 3, 1, 0.9), (69, 5, 1, 0.8), (72, 6, 2, 1.0), (70, 8, 1, 0.9),
                (69, 10, 1, 0.8), (67, 11, 1, 0.9), (69, 13, 1, 0.8), (65, 14, 2, 1.0),
            ];
            let answer = vec![
                (69, 0, 1, 1.0), (69, 2, 1, 0.8), (70, 3, 1, 0.9), (69, 5, 1, 0.8), (72, 6, 2, 1.0), (74, 8, 1, 0.9),
                (72, 10, 1, 0.8), (70, 11, 1, 0.9), (69, 13, 1, 0.8), (69, 14, 2, 1.0),
            ];
            b.synth("Cowbell", bell, 0.6, fx(0.5, 0.25, 0.2, 0.0), 0, [riff.clone(), answer.clone(), riff, answer]);
            b
        }
        "pop" => {
            let mut b = Builder::new(110.0, 0, Scale::Major, 0.0);
            b.drum(Kick, 1.0, DRY, 0, "x.....x.x.......", Some("x.....x.x.....x."));
            b.drum(Snare, 0.75, fx(0.0, 0.0, 0.2, 0.0), 0, "....x.......x...", Some("....x.......x.xx"));
            b.drum(HatClosed, 0.45, DRY, 0, "x.x.x.x.x.x.x.x.", None);
            b.drum(Tambourine, 0.35, DRY, 4, "..x...x...x...x.", None);
            b.drum(Clap, 0.5, fx(0.0, 0.0, 0.3, 0.0), 4, "....x.......x...", None);
            let bass = SynthParams { pluck: 0.25, octave: -1, ..synth(Wave::Triangle, 0.7, 0.0, 0.15) };
            b.synth("Bass", bass, 1.0, fx(0.2, 0.0, 0.0, 0.0), 0, bars([[48], [55], [57], [53]], |c| {
                vec![(c[0], 0, 3, 1.0), (c[0], 6, 2, 0.8), (c[0], 8, 3, 0.9), (c[0], 14, 2, 0.8)]
            }));
            let keys = SynthParams { pluck: 0.45, ..synth(Wave::Epiano, 0.75, 0.0, 0.3) };
            let chords = [[60, 64, 67], [59, 62, 67], [57, 60, 64], [57, 60, 65]];
            b.synth("Piano", keys, 0.85, fx(0.1, 0.0, 0.25, 0.0), 0, bars(chords, |c| stabs(c, &[0, 4, 8, 12], 3, 0.75)));
            let lead = SynthParams { pluck: 0.5, thickness: 0.2, ..synth(Wave::Square, 0.6, 0.0, 0.25) };
            b.synth("Tune", lead, 0.5, fx(0.0, 0.35, 0.3, 0.0), 4, [
                vec![(76, 0, 2, 0.9), (76, 2, 2, 0.7), (79, 4, 4, 0.9), (76, 10, 2, 0.8), (74, 12, 4, 0.8)],
                vec![(74, 0, 2, 0.9), (74, 2, 2, 0.7), (79, 4, 4, 0.9), (74, 10, 2, 0.8), (71, 12, 4, 0.8)],
                vec![(72, 0, 2, 0.9), (72, 2, 2, 0.7), (76, 4, 4, 0.9), (72, 10, 2, 0.8), (69, 12, 4, 0.8)],
                vec![(72, 0, 2, 0.9), (74, 2, 2, 0.7), (77, 4, 4, 0.9), (76, 10, 2, 0.8), (74, 12, 4, 0.8)],
            ]);
            b
        }
        "kpop" => {
            let mut b = Builder::new(128.0, 6, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, fx(0.1, 0.0, 0.0, 0.0), 0, "x..x..x...x..x..", Some("x..x..x...x.x.xx"));
            b.drum(Clap, 0.75, fx(0.0, 0.0, 0.3, 0.0), 0, "....x.......x...", None);
            b.drum(Snap, 0.5, fx(0.0, 0.3, 0.2, 0.0), 0, "....x.......x...", None);
            b.drum(HatClosed, 0.45, DRY, 0, "x.x.x.3.x.x.x.4.", Some("x.x.3.x.x.4.2.4."));
            b.drum(Impact, 0.7, fx(0.0, 0.0, 0.4, 0.0), 4, "x...............", None);
            b.only_first_bar();
            let bass = SynthParams { pluck: 0.3, glide: 0.25, ..synth(Wave::Sine, 1.0, 0.0, 0.2) };
            b.synth("Bass", bass, 0.9, fx(0.4, 0.0, 0.0, 0.0), 0, bars([[42], [38], [45], [40]], |c| {
                vec![(c[0], 0, 3, 1.0), (c[0], 3, 3, 0.8), (c[0], 6, 4, 0.9), (c[0], 10, 3, 0.8), (c[0] + 12, 13, 2, 0.9)]
            }));
            let saws = SynthParams { thickness: 1.0, pluck: 0.25, ..synth(Wave::Saw, 0.7, 0.0, 0.3) };
            let chords = [[66, 69, 73], [62, 66, 69], [64, 69, 73], [64, 68, 71]];
            b.synth("Big chords", saws, 0.5, fx(0.1, 0.0, 0.35, 0.5), 4, bars(chords, |c| stabs(c, &[0, 3, 6, 10, 13], 2, 0.9)));
            let bell = SynthParams { pluck: 0.7, octave: 1, ..synth(Wave::Bell, 0.8, 0.0, 0.35) };
            b.synth("Hook", bell, 0.35, fx(0.0, 0.4, 0.35, 0.0), 0, [
                vec![(61, 0, 2, 0.9), (64, 3, 2, 0.8), (66, 6, 2, 0.9), (64, 10, 2, 0.7), (61, 13, 2, 0.8)],
                vec![(62, 0, 2, 0.9), (66, 3, 2, 0.8), (69, 6, 2, 0.9), (66, 10, 2, 0.7), (62, 13, 2, 0.8)],
                vec![(61, 0, 2, 0.9), (64, 3, 2, 0.8), (69, 6, 2, 0.9), (64, 10, 2, 0.7), (61, 13, 2, 0.8)],
                vec![(59, 0, 2, 0.9), (64, 3, 2, 0.8), (68, 6, 2, 0.9), (66, 10, 2, 0.7), (64, 13, 2, 0.8)],
            ]);
            b
        }
        "rock" => {
            let mut b = Builder::new(140.0, 4, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, fx(0.15, 0.0, 0.1, 0.0), 0, "x.....x.x.....x.", Some("x.....x.x...x.x."));
            b.drum(Snare, 0.85, fx(0.15, 0.0, 0.25, 0.0), 0, "....X.......X...", Some("....X.....o.XxXX"));
            b.drum(HatClosed, 0.45, DRY, 0, "X.x.X.x.X.x.X.x.", None);
            b.drum(Crash, 0.55, fx(0.0, 0.0, 0.3, 0.0), 0, "x...............", None);
            b.only_first_bar();
            b.drum(Tom, 0.6, fx(0.2, 0.0, 0.2, 0.0), 4, "................", Some("..........xx..x."));
            let guitar = SynthParams { pluck: 0.3, ..synth(Wave::String, 0.7, 0.0, 0.15) };
            let chords = [[40, 47, 52], [36, 43, 48], [43, 50, 55], [38, 45, 50]];
            b.synth("Guitar", guitar, 0.8, fx(0.8, 0.0, 0.15, 0.0), 0, bars(chords, |c| {
                (0..8).flat_map(|i| chord(c, i * 2, 2, if i % 2 == 0 { 1.0 } else { 0.7 })).collect()
            }));
            let bass = SynthParams { pluck: 0.2, octave: -1, ..synth(Wave::Square, 0.4, 0.0, 0.1) };
            b.synth("Bass", bass, 0.85, fx(0.3, 0.0, 0.0, 0.0), 0, bars([[52], [48], [55], [50]], |c| {
                (0..8).map(|i| (c[0], i * 2, 2, if i % 2 == 0 { 1.0 } else { 0.75 })).collect()
            }));
            let lead = SynthParams { glide: 0.2, resonance: 0.3, bite: 0.3, ..synth(Wave::Pulse, 0.65, 0.0, 0.25) };
            b.synth("Lead", lead, 0.4, fx(0.7, 0.35, 0.3, 0.0), 4, [
                vec![(76, 0, 6, 0.9), (79, 6, 2, 0.8), (76, 8, 4, 0.9), (74, 12, 4, 0.8)],
                vec![(72, 0, 6, 0.9), (76, 6, 2, 0.8), (79, 8, 8, 0.9)],
                vec![(79, 0, 4, 0.9), (78, 4, 4, 0.8), (74, 8, 8, 0.9)],
                vec![(74, 0, 4, 0.9), (76, 4, 4, 0.8), (78, 8, 4, 0.9), (81, 12, 4, 1.0)],
            ]);
            b
        }
        "dnb" => {
            let mut b = Builder::new(174.0, 5, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, fx(0.15, 0.0, 0.0, 0.0), 0, "x.........x.....", Some("x.........x..x.."));
            b.drum(Snare, 0.85, fx(0.15, 0.0, 0.2, 0.0), 0, "....X..o.o..X...", Some("....X..o.o..X.oX"));
            b.drum(HatClosed, 0.45, DRY, 0, "x.x.x.x.x.x.x.x.", None);
            b.drum(Shaker, 0.3, DRY, 4, "xoxoxoxoxoxoxoxo", None);
            b.drum(Ride, 0.35, DRY, 4, "x...x...x...x...", None);
            let reese = SynthParams { thickness: 1.0, octave: -1, glide: 0.3, ..synth(Wave::Saw, 0.3, 0.0, 0.2) };
            b.synth("Bass", reese, 0.85, fx(0.5, 0.0, 0.0, 0.3), 0, [
                vec![(53, 0, 6, 1.0), (53, 6, 4, 0.8), (56, 10, 6, 0.9)],
                vec![(53, 0, 6, 1.0), (53, 6, 4, 0.8), (51, 10, 6, 0.9)],
                vec![(49, 0, 6, 1.0), (49, 6, 4, 0.8), (51, 10, 6, 0.9)],
                vec![(48, 0, 6, 1.0), (48, 6, 4, 0.8), (60, 10, 2, 0.9), (48, 12, 4, 0.9)],
            ]);
            let pad = SynthParams { thickness: 0.7, ..synth(Wave::Saw, 0.45, 0.6, 0.7) };
            let chords = [[65, 68, 72], [61, 65, 68], [63, 68, 72], [63, 67, 70]];
            b.synth("Pad", pad, 0.4, fx(0.0, 0.0, 0.6, 0.3), 0, bars(chords, |c| chord(c, 0, 16, 0.7)));
            b
        }
        "lofi" => {
            let mut b = Builder::new(80.0, 0, Scale::Major, 0.6);
            b.drum(Kick, 0.9, fx(0.15, 0.0, 0.0, 0.0), 0, "x.....x...x.....", Some("x.....x...x..o.."));
            b.drum(Rim, 0.6, fx(0.1, 0.0, 0.2, 0.0), 0, "....x.......x...", None);
            b.drum(HatClosed, 0.35, DRY, 0, "x.o.x.o.x.o.x.o.", None);
            b.drum(Shaker, 0.25, DRY, 4, "..o...o...o...o.", None);
            let sub = SynthParams { octave: -1, ..synth(Wave::Sine, 1.0, 0.02, 0.25) };
            b.synth("Bass", sub, 0.85, fx(0.15, 0.0, 0.0, 0.0), 0, bars([[48], [45], [50], [43]], |c| {
                vec![(c[0], 0, 5, 0.9), (c[0], 6, 2, 0.6), (c[0], 10, 4, 0.8)]
            }));
            let keys = SynthParams { pluck: 0.45, ..synth(Wave::Epiano, 0.5, 0.01, 0.45) };
            let chords = [[60, 64, 67, 71], [57, 60, 64, 67], [62, 65, 69, 72], [55, 59, 62, 65]];
            b.synth("Keys", keys, 0.6, fx(0.2, 0.0, 0.4, 0.0), 0, bars(chords, |c| {
                [chord(c, 0, 6, 0.65), chord(c, 10, 5, 0.5)].concat()
            }));
            let bell = SynthParams { pluck: 0.75, octave: 1, ..synth(Wave::Bell, 0.5, 0.0, 0.4) };
            b.synth("Twinkle", bell, 0.25, fx(0.0, 0.5, 0.5, 0.0), 4, [
                vec![(67, 2, 2, 0.6), (71, 8, 2, 0.5)],
                vec![(64, 2, 2, 0.6), (67, 8, 2, 0.5), (72, 14, 2, 0.4)],
                vec![(69, 2, 2, 0.6), (72, 8, 2, 0.5)],
                vec![(67, 2, 2, 0.6), (65, 8, 2, 0.5), (62, 14, 2, 0.4)],
            ]);
            b
        }
        "reggaeton" => {
            let mut b = Builder::new(96.0, 9, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, DRY, 0, "x...x...x...x...", Some("x...x...x...x.x."));
            b.drum(Snare, 0.9, fx(0.1, 0.0, 0.2, 0.0), 0, "...x..x....x..x.", Some("...x..x....x.xxx"));
            b.drum(HatClosed, 0.6, DRY, 2, "x.x.x.x.x.x.x.x.", None);
            b.drum(Shaker, 0.5, DRY, 4, "xxoxxxoxxxoxxxox", None);
            b.drum(Conga, 0.7, fx(0.0, 0.0, 0.2, 0.0), 4, "......x..x....x.", None);
            let bass = SynthParams { pluck: 0.4, octave: -1, sub: 0.5, ..synth(Wave::Sine, 0.8, 0.0, 0.15) };
            b.synth("Bass", bass, 0.6, fx(0.35, 0.0, 0.0, 0.3), 0, bars([[57], [53], [48], [55]], |c| {
                vec![(c[0], 0, 3, 1.0), (c[0], 3, 3, 0.8), (c[0], 6, 2, 0.9), (c[0], 8, 3, 1.0), (c[0] + 7, 11, 3, 0.8), (c[0], 14, 2, 0.8)]
            }));
            let pluck = SynthParams { pluck: 0.8, bite: 0.4, ..synth(Wave::Square, 0.5, 0.0, 0.2) };
            let chords = [[57, 60, 64], [53, 57, 60], [48, 52, 55], [55, 59, 62]];
            b.synth("Pluck", pluck, 0.9, fx(0.0, 0.35, 0.3, 0.0), 2, bars(chords, |c| {
                vec![(c[2] + 12, 0, 2, 0.9), (c[1] + 12, 3, 2, 0.7), (c[2] + 12, 6, 2, 0.8), (c[0] + 12, 10, 2, 0.7), (c[1] + 12, 12, 2, 0.8)]
            }));
            b
        }
        "drill" => {
            let mut b = Builder::new(142.0, 2, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, fx(0.2, 0.0, 0.0, 0.0), 0, "x......x..x.....", Some("x......x..x..x.."));
            b.drum(TrapSnare, 0.85, fx(0.2, 0.0, 0.25, 0.0), 0, "........x.....x.", Some("........x...x.xx"));
            b.drum(HatClosed, 0.7, DRY, 0, "x.xx.x3.x.xx.x2.", Some("x.xx.x3.x.x3x344"));
            b.drum(HatOpen, 0.6, fx(0.0, 0.0, 0.15, 0.0), 4, "......x.........", None);
            b.drum(Rim, 0.7, fx(0.0, 0.4, 0.2, 0.0), 2, "...x......x..o..", None);
            let sub = SynthParams { pluck: 0.3, octave: -1, glide: 0.5, ..synth(Wave::Sine, 1.0, 0.0, 0.3) };
            b.synth("808", sub, 0.65, fx(0.5, 0.0, 0.0, 0.0), 0, [
                vec![(50, 0, 7, 1.0), (50, 7, 3, 0.8), (53, 10, 6, 0.9)],
                vec![(50, 0, 7, 1.0), (48, 7, 3, 0.8), (46, 10, 6, 0.9)],
                vec![(46, 0, 7, 1.0), (46, 7, 3, 0.8), (53, 10, 6, 0.9)],
                vec![(45, 0, 7, 1.0), (45, 7, 3, 0.8), (57, 10, 3, 0.9), (49, 13, 3, 0.9)],
            ]);
            let keys = SynthParams { pluck: 0.5, ..synth(Wave::Epiano, 0.4, 0.0, 0.5) };
            b.synth("Dark keys", keys, 0.9, fx(0.0, 0.3, 0.5, 0.0), 0, [
                vec![(62, 0, 3, 0.9), (65, 3, 3, 0.7), (69, 6, 4, 0.8), (68, 12, 4, 0.7)],
                vec![(62, 0, 3, 0.9), (65, 3, 3, 0.7), (70, 6, 4, 0.8), (69, 12, 4, 0.7)],
                vec![(58, 0, 3, 0.9), (62, 3, 3, 0.7), (65, 6, 4, 0.8), (64, 12, 4, 0.7)],
                vec![(57, 0, 3, 0.9), (61, 3, 3, 0.7), (64, 6, 6, 0.8), (61, 12, 4, 0.7)],
            ]);
            b
        }
        "synthwave" => {
            let mut b = Builder::new(100.0, 9, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, DRY, 0, "x...x...x...x...", None);
            b.drum(Snare, 0.95, fx(0.1, 0.0, 0.6, 0.0), 0, "....x.......x...", Some("....x.......x.xx"));
            b.drum(HatClosed, 0.6, DRY, 2, "x.x.x.x.x.x.x.x.", None);
            b.drum(TomLow, 0.6, fx(0.0, 0.0, 0.4, 0.0), 4, "................", Some("..........x.x.xx"));
            b.drum(Crash, 0.6, fx(0.0, 0.0, 0.4, 0.0), 4, "x...............", None);
            b.only_first_bar();
            let bass = SynthParams { octave: -1, pluck: 0.5, bite: 0.3, ..synth(Wave::Saw, 0.35, 0.0, 0.1) };
            b.synth("Bass", bass, 0.95, fx(0.2, 0.0, 0.0, 0.3), 0, bars([[57], [53], [60], [55]], |c| {
                (0..16).map(|s| (c[0] - if s % 2 == 0 { 0 } else { 12 }.min(c[0] - 36), s, 1, if s % 4 == 0 { 1.0 } else { 0.7 })).collect()
            }));
            let pad = SynthParams { thickness: 0.8, ..synth(Wave::Saw, 0.5, 0.4, 0.6) };
            let chords = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
            b.synth("Pad", pad, 0.8, fx(0.0, 0.0, 0.5, 0.3), 0, bars(chords, |c| chord(c, 0, 16, 0.7)));
            let lead = SynthParams { glide: 0.15, ..synth(Wave::Square, 0.65, 0.01, 0.3) };
            b.synth("Lead", lead, 0.75, fx(0.0, 0.45, 0.35, 0.0), 4, [
                vec![(76, 0, 4, 0.9), (72, 4, 2, 0.8), (69, 6, 6, 0.9)],
                vec![(72, 0, 4, 0.9), (69, 4, 2, 0.8), (65, 6, 6, 0.9)],
                vec![(72, 0, 4, 0.9), (76, 4, 2, 0.8), (79, 6, 6, 0.9)],
                vec![(74, 0, 4, 0.9), (71, 4, 2, 0.8), (67, 6, 4, 0.9), (71, 12, 4, 0.8)],
            ]);
            b
        }
        "garage" => {
            let mut b = Builder::new(132.0, 2, Scale::Minor, 0.35);
            b.drum(Kick, 1.0, DRY, 0, "x.........x.....", Some("x.........x..x.."));
            b.drum(Snare, 0.95, fx(0.0, 0.0, 0.2, 0.0), 0, "....x.......x...", Some("....x.......x..o"));
            b.drum(HatClosed, 0.7, DRY, 0, "..x.o.x...x.o.xo", None);
            b.drum(HatOpen, 0.6, DRY, 2, "......x.......x.", None);
            b.drum(Rim, 0.65, fx(0.0, 0.3, 0.2, 0.0), 4, ".......x.o......", None);
            let bass = SynthParams { octave: -1, pluck: 0.4, ..synth(Wave::Organ, 0.5, 0.0, 0.12) };
            b.synth("Organ bass", bass, 1.0, fx(0.3, 0.0, 0.0, 0.3), 0, bars([[50], [46], [43], [45]], |c| {
                vec![(c[0], 0, 2, 1.0), (c[0], 3, 1, 0.7), (c[0] + 12, 6, 2, 0.9), (c[0], 10, 2, 1.0), (c[0] + 7, 13, 2, 0.8)]
            }));
            let keys = SynthParams { pluck: 0.5, ..synth(Wave::Epiano, 0.7, 0.0, 0.25) };
            let chords = [[62, 65, 69, 72], [58, 62, 65, 69], [55, 58, 62, 65], [57, 61, 64, 67]];
            b.synth("Chords", keys, 0.85, fx(0.0, 0.3, 0.35, 0.3), 2, bars(chords, |c| stabs(c, &[2, 7, 10], 2, 0.8)));
            b
        }
        "afrobeats" => {
            let mut b = Builder::new(104.0, 5, Scale::Major, 0.2);
            b.drum(Kick, 1.0, DRY, 0, "x.....x...x.....", Some("x.....x...x..x.."));
            b.drum(Rim, 0.8, fx(0.0, 0.0, 0.15, 0.0), 0, "...x..x....x..x.", None);
            b.drum(Shaker, 0.6, DRY, 0, "xoxxxoxxxoxxxoxx", None);
            b.drum(Conga, 0.75, fx(0.0, 0.0, 0.2, 0.0), 2, "..x....xx...x..x", None);
            b.drum(Snap, 0.75, fx(0.0, 0.0, 0.25, 0.0), 4, "....x.......x...", None);
            let bass = SynthParams { octave: -1, pluck: 0.5, sub: 0.4, ..synth(Wave::Sine, 0.8, 0.0, 0.15) };
            b.synth("Bass", bass, 0.8, fx(0.25, 0.0, 0.0, 0.2), 0, bars([[53], [50], [58], [48]], |c| {
                vec![(c[0], 0, 3, 1.0), (c[0], 6, 2, 0.8), (c[0] + 7, 10, 2, 0.9), (c[0] + 12, 13, 2, 0.8)]
            }));
            let bell = SynthParams { pluck: 0.7, ..synth(Wave::Bell, 0.7, 0.0, 0.4) };
            b.synth("Bells", bell, 0.9, fx(0.0, 0.35, 0.3, 0.0), 2, [
                vec![(69, 0, 2, 0.9), (72, 3, 2, 0.7), (77, 6, 3, 0.9), (72, 11, 2, 0.7), (69, 14, 2, 0.7)],
                vec![(69, 0, 2, 0.9), (74, 3, 2, 0.7), (77, 6, 3, 0.9), (74, 11, 2, 0.7), (69, 14, 2, 0.7)],
                vec![(70, 0, 2, 0.9), (74, 3, 2, 0.7), (77, 6, 3, 0.9), (74, 11, 2, 0.7), (70, 14, 2, 0.7)],
                vec![(67, 0, 2, 0.9), (72, 3, 2, 0.7), (76, 6, 3, 0.9), (72, 11, 2, 0.7), (67, 14, 2, 0.7)],
            ]);
            let keys = SynthParams { pluck: 0.4, ..synth(Wave::Epiano, 0.6, 0.0, 0.3) };
            let chords = [[65, 69, 72], [62, 65, 69], [58, 62, 65], [60, 64, 67]];
            b.synth("Keys", keys, 0.85, fx(0.0, 0.0, 0.3, 0.0), 4, bars(chords, |c| stabs(c, &[0, 6, 11], 3, 0.7)));
            b
        }
        "trance" => {
            let mut b = Builder::new(138.0, 9, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, DRY, 0, "x...x...x...x...", Some("x...x...x...x.xx"));
            b.drum(HatOpen, 0.65, DRY, 0, "..x...x...x...x.", None);
            b.drum(HatClosed, 0.55, DRY, 2, "xxoxxxoxxxoxxxox", None);
            b.drum(Clap, 0.9, fx(0.0, 0.0, 0.4, 0.0), 2, "....x.......x...", None);
            b.drum(Crash, 0.6, fx(0.0, 0.0, 0.4, 0.0), 4, "x...............", None);
            b.only_first_bar();
            let bass = SynthParams { octave: -1, pluck: 0.4, ..synth(Wave::Saw, 0.35, 0.0, 0.1) };
            b.synth("Bass", bass, 0.95, fx(0.25, 0.0, 0.0, 0.6), 0, bars([[57], [53], [48], [55]], |c| {
                vec![(c[0], 2, 2, 0.9), (c[0], 6, 2, 0.9), (c[0], 10, 2, 0.9), (c[0], 14, 2, 0.9)]
            }));
            let saws = SynthParams { thickness: 1.0, ..synth(Wave::Saw, 0.6, 0.02, 0.4) };
            let chords = [[57, 60, 64, 69], [53, 57, 60, 65], [55, 60, 64, 67], [55, 59, 62, 67]];
            b.synth("Supersaw", saws, 0.9, fx(0.0, 0.2, 0.45, 0.75), 2, bars(chords, |c| chord(c, 0, 16, 0.8)));
            let pluck = SynthParams { pluck: 0.85, bite: 0.5, ..synth(Wave::Saw, 0.5, 0.0, 0.2) };
            b.synth("Arp", pluck, 0.85, fx(0.0, 0.45, 0.35, 0.3), 0, bars(chords, |c| {
                (0..16).map(|s| (c[[0, 1, 2, 3, 2, 1][s % 6]] + 12, s, 1, if s % 4 == 0 { 0.9 } else { 0.7 })).collect()
            }));
            b
        }
        "dubstep" => {
            let mut b = Builder::new(140.0, 4, Scale::Minor, 0.0);
            b.drum(Kick, 1.0, fx(0.3, 0.0, 0.0, 0.0), 0, "x.........x.....", Some("x.........x..xx."));
            b.drum(Snare, 0.9, fx(0.3, 0.0, 0.35, 0.0), 0, "........x.......", Some("........x...oox2"));
            b.drum(HatClosed, 0.6, DRY, 2, "x...x.x.x...x.3.", None);
            b.drum(SubDrop, 0.6, DRY, 4, "x...............", None);
            b.only_first_bar();
            let sub = SynthParams { octave: -1, ..synth(Wave::Sine, 1.0, 0.0, 0.2) };
            b.synth("Sub", sub, 0.7, fx(0.2, 0.0, 0.0, 0.0), 0, bars([[52], [52], [48], [50]], |c| vec![(c[0], 0, 14, 1.0)]));
            let growl = SynthParams { thickness: 0.7, resonance: 0.6, octave: -1, noise: 0.15, ..synth(Wave::Saw, 0.8, 0.0, 0.1) };
            b.synth("Wobble bass", growl, 0.75, fx(0.6, 0.0, 0.1, 0.0), 2, [
                vec![(52, 0, 8, 1.0), (52, 10, 3, 0.9), (55, 13, 3, 0.9)],
                vec![(52, 0, 8, 1.0), (59, 10, 2, 0.9), (57, 12, 4, 0.9)],
                vec![(48, 0, 8, 1.0), (48, 10, 3, 0.9), (52, 13, 3, 0.9)],
                vec![(50, 0, 6, 1.0), (50, 6, 2, 0.9), (54, 10, 6, 1.0)],
            ]);
            let track = b.p.tracks.last().unwrap().id;
            let wobble = Wobble { target: WobbleTarget::Filter, steps: 2, depth: 1.0, shape: WobbleShape::Smooth };
            b.p.apply(Command::SetWobble { track, wobble }).unwrap();
            let pad = SynthParams { thickness: 0.5, ..synth(Wave::Triangle, 0.5, 0.5, 0.6) };
            let chords = [[64, 67, 71], [64, 67, 72], [60, 64, 67], [62, 66, 69]];
            b.synth("Pad", pad, 0.8, fx(0.0, 0.2, 0.6, 0.0), 0, bars(chords, |c| chord(c, 0, 16, 0.7)));
            b
        }
        "disco" => {
            let mut b = Builder::new(118.0, 2, Scale::Dorian, 0.0);
            b.drum(Kick, 1.0, DRY, 0, "x...x...x...x...", Some("x...x...x...x.x."));
            b.drum(HatOpen, 0.65, DRY, 0, "..x...x...x...x.", None);
            b.drum(HatClosed, 0.55, DRY, 2, "x.o.x.o.x.o.x.o.", None);
            b.drum(Clap, 0.9, fx(0.0, 0.0, 0.3, 0.0), 0, "....x.......x...", None);
            b.drum(Cowbell, 0.6, DRY, 4, "x.....x...x.....", None);
            b.drum(Tambourine, 0.55, DRY, 4, "..x...x...x...x.", None);
            let bass = SynthParams { octave: -1, pluck: 0.5, bite: 0.3, ..synth(Wave::Square, 0.4, 0.0, 0.1) };
            b.synth("Bass", bass, 0.6, fx(0.2, 0.0, 0.0, 0.2), 0, bars([[50], [55], [48], [57]], |c| {
                (0..8).map(|i| (c[0] + if i % 2 == 0 { 0 } else { 12 }, i * 2, 2, if i % 2 == 0 { 1.0 } else { 0.75 })).collect()
            }));
            let keys = SynthParams { pluck: 0.5, ..synth(Wave::Epiano, 0.75, 0.0, 0.2) };
            let chords = [[62, 65, 69, 72], [62, 67, 71, 74], [60, 64, 67, 71], [61, 64, 69, 72]];
            b.synth("Chords", keys, 0.7, fx(0.0, 0.15, 0.3, 0.0), 0, bars(chords, |c| stabs(c, &[2, 5, 10, 13], 2, 0.8)));
            let strings = SynthParams { thickness: 0.6, ..synth(Wave::Saw, 0.6, 0.15, 0.4) };
            b.synth("Strings", strings, 0.85, fx(0.0, 0.0, 0.45, 0.0), 4, bars(chords, |c| vec![(c[1] + 12, 0, 12, 0.7), (c[2] + 12, 12, 4, 0.7)]));
            b
        }
        _ => return None,
    };
    debug_assert!(b.p.tracks.iter().all(|t| match &t.source {
        Source::Drum { steps, .. } => steps.len() == PATTERNS,
        Source::Synth { notes, .. } => notes.len() == PATTERNS,
    }));
    Some(b.p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{render, What};

    #[test]
    fn every_template_is_a_valid_eight_bar_song() {
        let mut ids = std::collections::HashSet::new();
        for template in TEMPLATES {
            assert!(ids.insert(template.id), "{} is listed twice", template.id);
            let project = build(template.id).unwrap_or_else(|| panic!("{} does not build", template.id));
            assert_eq!(project.song_bars(), 8, "{}", template.id);
            assert!(project.tracks.len() >= 5, "{} is too thin", template.id);
            // Surviving a save and load proves it respects every limit a song file must.
            let json = serde_json::to_string(&project).unwrap();
            let loaded: Project = serde_json::from_str(&json).unwrap();
            assert_eq!(loaded.validated().unwrap(), project, "{}", template.id);
        }
        assert!(build("polka").is_none());
    }

    #[test]
    fn every_template_sounds_full_without_being_crushed() {
        for template in TEMPLATES {
            let project = build(template.id).unwrap();
            let samples = render(&project, What::Song);
            let body = &samples[..samples.len() - 2 * 3 * 44_100];
            let rms = (body.iter().map(|s| s * s).sum::<f32>() / body.len() as f32).sqrt();
            let level = 20.0 * rms.log10();
            let near_max = body.iter().filter(|s| s.abs() > 0.95).count() as f32 / body.len() as f32;
            println!("{:8} level {level:6.1} dB, near max {:.3}%", template.id, near_max * 100.0);
            assert!((-20.0..=-5.0).contains(&level), "{} sits at {level} dB", template.id);
            assert!(near_max < 0.01, "{} is clipping ({near_max})", template.id);
            assert!(samples.iter().all(|s| s.is_finite()));
            // Every track has something to play, is turned up, and appears in the song.
            for track in &project.tracks {
                let has_content = match &track.source {
                    Source::Drum { steps, .. } => steps.iter().flatten().any(|k| *k != 0),
                    Source::Synth { notes, .. } => notes.iter().any(|n| !n.is_empty()),
                };
                let placed = track.song.iter().any(|cell| cell.is_some());
                assert!(has_content && placed && track.volume > 0.0, "{}: {} is silent", template.id, track.name);
            }
        }
    }
}
