//! MIDI: listening to keyboards and pads that are plugged in, and reading
//! and writing standard MIDI files (`.mid`) so songs can travel to and from
//! other music programs.

use crate::export::What;
use crate::project::{
    step, Command, NoteSpec, Project, Sound, Source, SynthParams, Wave, MAX_NOTES, MAX_PITCH, MAX_TRACKS, MIN_PITCH,
    PATTERNS, SONG_BARS, STEPS,
};
use midly::num::{u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

/// Ticks per quarter note in the files we write; a step is a quarter of that.
const PPQ: u32 = 480;
const STEP_TICKS: u32 = PPQ / 4;
/// The MIDI channel that always means "drums" (the tenth, counting from one).
const DRUMS: u8 = 9;
/// Imported songs are cut into pieces of this many bars, one pattern each.
const CHUNK_BARS: usize = 4;

// ---------------------------------------------------------------------------
// Keyboards and pads

static DEVICES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Names of the keyboards and pads that are connected right now.
pub fn devices() -> Vec<String> {
    DEVICES.lock().unwrap().clone()
}

/// What a keyboard said: a key went down (with how hard, 0 to 1) or came up.
fn parse(message: &[u8]) -> Option<(u8, f32, bool)> {
    let [status, pitch, velocity, ..] = *message else { return None };
    match status & 0xf0 {
        0x90 if velocity > 0 => Some((pitch & 0x7f, velocity as f32 / 127.0, true)),
        0x80 | 0x90 => Some((pitch & 0x7f, 0.0, false)),
        _ => None,
    }
}

/// Must be called once on the main thread before [`watch`]: on macOS the
/// system only reports keyboards plugged in later to the thread that first
/// asked, and that thread has to be one that keeps handling system events.
pub fn init() {
    if let Ok(input) = midir::MidiInput::new("Stepple") {
        std::mem::forget(input);
    }
}

/// Keeps listening to every keyboard that is plugged in, including ones
/// connected later. `on_note` gets (pitch, loudness, key went down);
/// `on_change` gets the device names whenever they change.
pub fn watch(
    on_note: impl Fn(u8, f32, bool) + Send + Sync + Clone + 'static,
    on_change: impl Fn(Vec<String>) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("midi-watch".into())
        .spawn(move || {
            let mut open: Vec<(String, midir::MidiInputConnection<()>)> = Vec::new();
            loop {
                if let Ok(scan) = midir::MidiInput::new("Stepple scan") {
                    let ports = scan.ports();
                    let names: Vec<String> = ports.iter().filter_map(|p| scan.port_name(p).ok()).collect();
                    let before = open.len();
                    open.retain(|(name, _)| names.contains(name));
                    let mut changed = open.len() != before;
                    for port in &ports {
                        let Ok(name) = scan.port_name(port) else { continue };
                        if open.iter().any(|(n, _)| *n == name) {
                            continue;
                        }
                        let Ok(mut input) = midir::MidiInput::new("Stepple") else { continue };
                        input.ignore(midir::Ignore::All);
                        let heard = on_note.clone();
                        let connection = input.connect(
                            port,
                            "stepple-in",
                            move |_, message, _| {
                                if let Some((pitch, velocity, down)) = parse(message) {
                                    if cfg!(debug_assertions) {
                                        eprintln!("midi: key {pitch} {}", if down { "down" } else { "up" });
                                    }
                                    heard(pitch, velocity, down);
                                }
                            },
                            (),
                        );
                        if let Ok(connection) = connection {
                            eprintln!("midi: listening to {name}");
                            open.push((name, connection));
                            changed = true;
                        }
                    }
                    if changed {
                        let names: Vec<String> = open.iter().map(|(n, _)| n.clone()).collect();
                        *DEVICES.lock().unwrap() = names.clone();
                        on_change(names);
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })
        .ok();
}

// ---------------------------------------------------------------------------
// Drum sounds and their General MIDI key numbers

fn drum_key(sound: Sound) -> u8 {
    match sound {
        Sound::Kick | Sound::HardKick => 36,
        Sound::DeepKick | Sound::Impact | Sound::SubDrop => 35,
        Sound::TomLow => 41,
        Sound::TomHigh => 50,
        Sound::Timbale => 65,
        Sound::Triangle => 81,
        Sound::Riser => 55,
        Sound::Snare => 38,
        Sound::TrapSnare => 40,
        Sound::Clap | Sound::Snap => 39,
        Sound::Rim => 37,
        Sound::HatClosed => 42,
        Sound::HatOpen => 46,
        Sound::Tom | Sound::Bass => 45,
        Sound::Crash => 49,
        Sound::Ride => 51,
        Sound::Tambourine => 54,
        Sound::Cowbell => 56,
        Sound::Bongo => 60,
        Sound::Conga => 63,
        Sound::Shaker => 70,
        Sound::Clave | Sound::Bleep => 75,
        Sound::Zap => 80,
    }
}

fn drum_sound(key: u8) -> Option<Sound> {
    Some(match key {
        35 | 36 => Sound::Kick,
        37 => Sound::Rim,
        38 | 40 => Sound::Snare,
        39 => Sound::Clap,
        41 | 43 => Sound::TomLow,
        45 | 47 => Sound::Tom,
        48 | 50 => Sound::TomHigh,
        65 | 66 => Sound::Timbale,
        80 | 81 => Sound::Triangle,
        42 | 44 => Sound::HatClosed,
        46 => Sound::HatOpen,
        49 | 52 | 55 | 57 => Sound::Crash,
        51 | 53 | 59 => Sound::Ride,
        54 => Sound::Tambourine,
        56 => Sound::Cowbell,
        60 | 61 => Sound::Bongo,
        62..=64 => Sound::Conga,
        69 | 70 | 82 => Sound::Shaker,
        75..=77 => Sound::Clave,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Writing a MIDI file

/// Which pattern, and which of its bars, a track plays in each bar of `what`.
fn plan(project: &Project, track: usize, what: What) -> Vec<Option<(usize, usize)>> {
    match what {
        What::Pattern { pattern, loops } => {
            let bars = project.pattern_bars[pattern] as usize;
            (0..bars * loops.max(1) as usize).map(|bar| Some((pattern, bar % bars))).collect()
        }
        What::Song => {
            let row = &project.tracks[track].song;
            (0..project.song_bars())
                .map(|bar| {
                    let pattern = row[bar]?;
                    // A run of the same letter walks through a long pattern's bars.
                    let mut run = 0;
                    while run < bar && row[bar - run - 1] == Some(pattern) {
                        run += 1;
                    }
                    Some((pattern, run % project.pattern_bars[pattern] as usize))
                })
                .collect()
        }
    }
}

/// The music as a standard MIDI file: one track per instrument, drums on the
/// drum channel. Sounds and effects do not travel; notes, timing and tempo do.
pub fn export(project: &Project, what: What) -> Result<Vec<u8>, String> {
    if let What::Pattern { pattern, .. } = what {
        if pattern >= PATTERNS {
            return Err(format!("Pattern {pattern} does not exist"));
        }
    }
    let anything_solo = project.tracks.iter().any(|t| t.solo);
    // (when, key up before key down, key, loudness or 0 for key up)
    let mut parts: Vec<(String, u8, Vec<(u32, bool, u8, u8)>)> = Vec::new();
    let mut next_channel = 0u8;

    for (index, track) in project.tracks.iter().enumerate() {
        if track.muted || (anything_solo && !track.solo) {
            continue;
        }
        let mut events = Vec::new();
        for (bar, cell) in plan(project, index, what).into_iter().enumerate() {
            let Some((pattern, bar_in)) = cell else { continue };
            let bar_tick = (bar * STEPS) as u32 * STEP_TICKS;
            let first = bar_in * STEPS;
            match &track.source {
                Source::Drum { sound, steps } => {
                    let key = drum_key(*sound);
                    for (i, kind) in steps[pattern][first..first + STEPS].iter().enumerate() {
                        let (velocity, hits) = match *kind {
                            step::OFF => continue,
                            step::LOUD => (127, 1),
                            step::SOFT => (45, 1),
                            step::DOUBLE => (95, 2),
                            step::TRIPLE => (95, 3),
                            step::QUAD => (95, 4),
                            _ => (100, 1),
                        };
                        let gap = STEP_TICKS / hits;
                        for hit in 0..hits {
                            let at = bar_tick + i as u32 * STEP_TICKS + hit * gap;
                            events.push((at, true, key, velocity));
                            events.push((at + gap / 2, false, key, 0));
                        }
                    }
                }
                Source::Synth { synth, notes, plugin } => {
                    // A plugin is not shifted by the built-in synth's octave setting.
                    let octave = if plugin.is_some() { 0 } else { synth.octave as i32 * 12 };
                    for note in notes[pattern].iter().filter(|n| (first..first + STEPS).contains(&n.start)) {
                        let key = (note.pitch as i32 + track.tune as i32 + octave).clamp(0, 127) as u8;
                        let at = bar_tick + (note.start - first) as u32 * STEP_TICKS;
                        let velocity = ((note.velocity * 127.0).round() as u8).clamp(1, 127);
                        events.push((at, true, key, velocity));
                        events.push((at + note.length as u32 * STEP_TICKS * 19 / 20, false, key, 0));
                    }
                }
            }
        }
        if events.is_empty() {
            continue;
        }
        // Keys come up before the next one goes down at the same moment.
        events.sort_by_key(|(at, down, key, _)| (*at, *down, *key));
        let channel = if matches!(track.source, Source::Drum { .. }) {
            DRUMS
        } else {
            let channel = next_channel;
            next_channel = (next_channel + 1) % 16;
            if next_channel == DRUMS {
                next_channel += 1;
            }
            channel
        };
        parts.push((track.name.clone(), channel, events));
    }
    if parts.is_empty() {
        return Err("There are no notes to put in a MIDI file yet".into());
    }

    let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical((PPQ as u16).into())));
    let micros = (60_000_000.0 / project.bpm as f64).round() as u32;
    smf.tracks.push(vec![
        TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)) },
        TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::Tempo(micros.min(0xff_ffff).into())) },
        TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) },
    ]);
    for (name, channel, events) in &parts {
        let channel = u4::from(*channel);
        let mut track = vec![TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::TrackName(name.as_bytes())) }];
        let mut now = 0;
        for (at, down, key, velocity) in events {
            let key = u7::from(*key);
            let message = if *down {
                MidiMessage::NoteOn { key, vel: u7::from(*velocity) }
            } else {
                MidiMessage::NoteOff { key, vel: u7::from(0) }
            };
            track.push(TrackEvent { delta: (at - now).into(), kind: TrackEventKind::Midi { channel, message } });
            now = *at;
        }
        track.push(TrackEvent { delta: 0.into(), kind: TrackEventKind::Meta(MetaMessage::EndOfTrack) });
        smf.tracks.push(track);
    }
    let mut bytes = Vec::new();
    smf.write(&mut bytes).map_err(|e| format!("Could not build the MIDI file: {e}"))?;
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Reading a MIDI file

/// A song made from a MIDI file, with remarks about anything that did not fit.
pub struct Imported {
    pub project: Project,
    pub remarks: Vec<String>,
}

/// One instrument's worth of notes found in the file.
#[derive(Default)]
struct Part {
    name: String,
    program: Option<u8>,
    /// (start step, length in steps, key, loudness 1 to 127)
    notes: Vec<(usize, usize, u8, u8)>,
}

/// A synth sound that is roughly in the family of a General MIDI instrument number.
fn wave_for(program: Option<u8>) -> Option<Wave> {
    Some(match program? {
        0..=7 => Wave::Epiano,
        8..=15 => Wave::Bell,
        16..=23 => Wave::Organ,
        24..=39 | 104..=107 => Wave::String,
        72..=79 => Wave::Sine,
        80 => Wave::Square,
        _ => return None,
    })
}

/// Turns a MIDI file into a song. The music is cut into four-bar pieces;
/// each track keeps up to eight different pieces (patterns A to H), laid
/// out in the song view in their original order.
pub fn import(bytes: &[u8]) -> Result<Imported, String> {
    let smf = Smf::parse(bytes).map_err(|_| "That does not look like a MIDI file".to_string())?;
    let Timing::Metrical(ppq) = smf.header.timing else {
        return Err("That MIDI file uses a timing style Stepple cannot read".into());
    };
    let step_ticks = (ppq.as_int() as f64 / 4.0).max(1.0);

    let mut tempo = None;
    // Keyed by (track in the file, channel) so both ways of storing several instruments work.
    let mut parts: BTreeMap<(usize, u8), Part> = BTreeMap::new();
    for (index, track) in smf.tracks.iter().enumerate() {
        let mut now = 0u64;
        let mut name = String::new();
        // Keys that are down: (channel, key) to (when, loudness).
        let mut down: BTreeMap<(u8, u8), (u64, u8)> = BTreeMap::new();
        for event in track {
            now += event.delta.as_int() as u64;
            match event.kind {
                TrackEventKind::Meta(MetaMessage::Tempo(micros)) if tempo.is_none() => {
                    tempo = Some(60_000_000.0 / micros.as_int().max(1) as f32);
                }
                TrackEventKind::Meta(MetaMessage::TrackName(text)) if name.is_empty() => {
                    name = String::from_utf8_lossy(text).trim().to_string();
                }
                TrackEventKind::Midi { channel, message } => {
                    let channel = channel.as_int();
                    let (key, velocity) = match message {
                        MidiMessage::NoteOn { key, vel } => (key.as_int(), vel.as_int()),
                        MidiMessage::NoteOff { key, .. } => (key.as_int(), 0),
                        MidiMessage::ProgramChange { program } => {
                            parts.entry((index, channel)).or_default().program.get_or_insert(program.as_int());
                            continue;
                        }
                        _ => continue,
                    };
                    if let Some((since, loudness)) = down.remove(&(channel, key)) {
                        let start = (since as f64 / step_ticks).round() as usize;
                        let length = (((now - since) as f64 / step_ticks).round() as usize).max(1);
                        parts.entry((index, channel)).or_default().notes.push((start, length, key, loudness));
                    }
                    if velocity > 0 {
                        down.insert((channel, key), (now, velocity));
                    }
                }
                _ => {}
            }
        }
        for ((track, _), part) in parts.iter_mut() {
            if *track == index && part.name.is_empty() {
                part.name = name.clone();
            }
        }
    }
    parts.retain(|_, part| !part.notes.is_empty());
    if parts.is_empty() {
        return Err("That MIDI file has no notes in it".into());
    }

    let mut remarks = Vec::new();
    let last_step = parts.values().flat_map(|p| p.notes.iter().map(|n| n.0)).max().unwrap_or(0);
    let mut bars = last_step / STEPS + 1;
    if bars > SONG_BARS {
        bars = SONG_BARS;
        remarks.push(format!("Only the first {SONG_BARS} bars were brought in; the file is longer."));
    }
    // A short file becomes one pattern of 1, 2 or 4 bars; anything longer is cut into 4-bar pieces.
    let chunk_bars = if bars <= CHUNK_BARS { bars.next_power_of_two() } else { CHUNK_BARS };
    let chunk_steps = chunk_bars * STEPS;
    let chunks = bars.div_ceil(chunk_bars);

    let mut project = Project::empty();
    project.apply(Command::SetBpm { bpm: tempo.unwrap_or(120.0) })?;
    for pattern in 0..PATTERNS.min(chunks) {
        project.apply(Command::SetPatternBars { pattern, bars: chunk_bars as u8 })?;
    }

    let mut left_out = 0;
    let mut too_varied = false;
    let mut too_busy = false;
    let mut unknown_drums = false;

    // Lays one track's pieces out: identical pieces share a pattern letter.
    // Returns the song row text; `write` stores a new piece under a letter.
    fn lay_out<T: PartialEq>(
        pieces: Vec<Option<T>>,
        chunk_bars: usize,
        bars: usize,
        too_varied: &mut bool,
        mut write: impl FnMut(usize, &T) -> Result<(), String>,
    ) -> Result<String, String> {
        let mut known: Vec<T> = Vec::new();
        let mut row = String::new();
        for (index, piece) in pieces.into_iter().enumerate() {
            let letter = match piece {
                None => None,
                Some(piece) => match known.iter().position(|k| *k == piece) {
                    Some(letter) => Some(letter),
                    None if known.len() < PATTERNS => {
                        write(known.len(), &piece)?;
                        known.push(piece);
                        Some(known.len() - 1)
                    }
                    None => {
                        *too_varied = true;
                        None
                    }
                },
            };
            let c = letter.map_or('.', |l| (b'A' + l as u8) as char);
            for _ in 0..chunk_bars.min(bars - index * chunk_bars) {
                row.push(c);
            }
        }
        Ok(row)
    }

    // Drums first: one track per drum sound that is used.
    let mut drums: BTreeMap<usize, (Sound, Vec<(usize, u8)>)> = BTreeMap::new();
    for ((_, channel), part) in &parts {
        if *channel != DRUMS {
            continue;
        }
        for (start, _, key, loudness) in &part.notes {
            match drum_sound(*key) {
                Some(sound) => drums.entry(sound.index()).or_insert((sound, Vec::new())).1.push((*start, *loudness)),
                None => unknown_drums = true,
            }
        }
    }
    for (sound, hits) in drums.into_values() {
        if project.tracks.len() >= MAX_TRACKS {
            left_out += 1;
            continue;
        }
        project.apply(Command::AddTrack { sound })?;
        let track = project.tracks.last().unwrap().id;
        let mut pieces: Vec<Option<String>> = Vec::new();
        for chunk in 0..chunks {
            let mut kinds = vec![step::OFF; chunk_steps];
            for (start, loudness) in hits.iter().filter(|(start, _)| start / chunk_steps == chunk) {
                let kind = match loudness {
                    0..=59 => step::SOFT,
                    60..=115 => step::HIT,
                    _ => step::LOUD,
                };
                let slot = &mut kinds[start % chunk_steps];
                // Two hits on one step: keep the stronger.
                if *slot == step::OFF || kind == step::LOUD || *slot == step::SOFT {
                    *slot = kind;
                }
            }
            let used = kinds.iter().any(|k| *k != step::OFF);
            pieces.push(used.then(|| kinds.iter().map(|k| step::to_char(*k)).collect()));
        }
        let mut work = project.clone();
        let row = lay_out(pieces, chunk_bars, bars, &mut too_varied, |pattern, steps: &String| {
            work.apply(Command::SetSteps { track, pattern, steps: steps.clone() })
        })?;
        work.apply(Command::SetSongRow { track, bar: 0, patterns: row })?;
        project = work;
    }

    // Then everything that plays notes.
    for ((_, channel), part) in &parts {
        if *channel == DRUMS {
            continue;
        }
        if project.tracks.len() >= MAX_TRACKS {
            left_out += 1;
            continue;
        }
        project.apply(Command::AddSynth)?;
        let track = project.tracks.last().unwrap().id;
        if !part.name.is_empty() {
            let name: String = part.name.chars().take(24).collect();
            project.apply(Command::RenameTrack { track, name })?;
        }
        if let Some(wave) = wave_for(part.program) {
            project.apply(Command::SetSynth { track, synth: SynthParams { wave, ..SynthParams::default() } })?;
        }
        // The piano roll covers four octaves. A part that sits lower or higher
        // is moved into view and the whole track tuned back to where it was.
        let lowest = part.notes.iter().map(|n| n.2 as i32).min().unwrap_or(60);
        let highest = part.notes.iter().map(|n| n.2 as i32).max().unwrap_or(60);
        let mut shift = 0;
        if lowest < MIN_PITCH as i32 {
            shift = ((MIN_PITCH as i32 - lowest + 11) / 12 * 12).min(24);
        } else if highest > MAX_PITCH as i32 {
            shift = -((highest - MAX_PITCH as i32 + 11) / 12 * 12).min(24);
        }
        if shift != 0 {
            project.apply(Command::SetTune { track, semitones: -shift as i8 })?;
        }
        let fold = |key: u8| {
            let mut pitch = key as i32 + shift;
            while pitch < MIN_PITCH as i32 {
                pitch += 12;
            }
            while pitch > MAX_PITCH as i32 {
                pitch -= 12;
            }
            pitch as u8
        };

        let mut pieces: Vec<Option<Vec<NoteSpec>>> = Vec::new();
        for chunk in 0..chunks {
            let mut notes: Vec<NoteSpec> = part
                .notes
                .iter()
                .filter(|(start, ..)| start / chunk_steps == chunk)
                .map(|(start, length, key, loudness)| {
                    let start = start % chunk_steps;
                    NoteSpec {
                        pitch: fold(*key),
                        start,
                        length: (*length).min(chunk_steps - start),
                        // Rounded so that tiny differences do not make two repeats count as different.
                        velocity: (*loudness as f32 / 127.0 * 20.0).round() / 20.0,
                    }
                })
                .collect();
            notes.sort_by(|a, b| (a.start, a.pitch).cmp(&(b.start, b.pitch)));
            notes.dedup_by(|a, b| a.start == b.start && a.pitch == b.pitch);
            if notes.len() > MAX_NOTES {
                notes.truncate(MAX_NOTES);
                too_busy = true;
            }
            pieces.push((!notes.is_empty()).then_some(notes));
        }
        let mut work = project.clone();
        let row = lay_out(pieces, chunk_bars, bars, &mut too_varied, |pattern, notes: &Vec<NoteSpec>| {
            work.apply(Command::SetNotes { track, pattern, notes: notes.clone() })
        })?;
        work.apply(Command::SetSongRow { track, bar: 0, patterns: row })?;
        project = work;
    }

    if left_out > 0 {
        remarks.push(format!("{left_out} instruments were left out; a song holds {MAX_TRACKS} tracks."));
    }
    if too_varied {
        remarks.push("Some tracks change too often to fit in eight patterns, so parts of them are silent.".into());
    }
    if too_busy {
        remarks.push(format!("Some very busy parts were thinned out to {MAX_NOTES} notes."));
    }
    if unknown_drums {
        remarks.push("Some unusual percussion sounds have no match here and were skipped.".into());
    }
    Ok(Imported { project, remarks })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_messages_are_understood() {
        assert_eq!(parse(&[0x90, 60, 127]), Some((60, 1.0, true)));
        assert_eq!(parse(&[0x93, 60, 0]), Some((60, 0.0, false)));
        assert_eq!(parse(&[0x80, 61, 64]), Some((61, 0.0, false)));
        assert_eq!(parse(&[0xb0, 64, 127]), None);
        assert_eq!(parse(&[0x90]), None);
    }

    #[test]
    fn a_song_survives_the_trip_through_a_midi_file() {
        let original = Project::starter();
        let bytes = export(&original, What::Song).unwrap();
        let Imported { project, remarks } = import(&bytes).unwrap();
        assert!(remarks.is_empty(), "{remarks:?}");
        assert_eq!(project.bpm, original.bpm);
        assert_eq!(project.song_bars(), original.song_bars());

        // The same notes come out when the copy is written again.
        assert_eq!(export(&project, What::Song).unwrap(), {
            // Track names differ (drum tracks are named after their sound), so compare the events only.
            let mut renamed = original.clone();
            for (track, copy) in renamed.tracks.iter_mut().zip(&project.tracks) {
                track.name = copy.name.clone();
            }
            // The starter's "Bass" drum has no General MIDI twin and comes back as a tom.
            export(&renamed, What::Song).unwrap()
        });
        // The melody is intact, note for note.
        let notes = |p: &Project| match &p.tracks.last().unwrap().source {
            Source::Synth { notes, .. } => {
                notes[0].iter().map(|n| (n.pitch, n.start, n.length)).collect::<Vec<_>>()
            }
            _ => panic!("the last track should be the synth"),
        };
        let mut expected = notes(&original);
        expected.sort_by_key(|n| (n.1, n.0));
        assert_eq!(notes(&project)[..expected.len()], expected[..]);
    }

    #[test]
    fn a_pattern_can_be_written_on_its_own() {
        let project = Project::starter();
        let once = export(&project, What::Pattern { pattern: 0, loops: 1 }).unwrap();
        let twice = export(&project, What::Pattern { pattern: 0, loops: 2 }).unwrap();
        assert!(twice.len() > once.len());
        assert!(export(&project, What::Pattern { pattern: 3, loops: 1 }).is_err(), "an empty pattern has no notes");
        assert!(import(b"not a midi file").is_err());
    }

    #[test]
    fn low_parts_are_moved_into_view_and_tuned_back() {
        let mut p = Project::empty();
        p.apply(Command::AddSynth).unwrap();
        let track = p.tracks[0].id;
        p.apply(Command::AddNote { track, pattern: 0, pitch: 40, start: 0, length: 4 }).unwrap();
        p.apply(Command::SetTune { track, semitones: -12 }).unwrap();
        p.tracks[0].song[0] = Some(0);
        // Sounds at key 28, below what the piano roll shows.
        let copy = import(&export(&p, What::Song).unwrap()).unwrap().project;
        assert_eq!(copy.tracks[0].tune, -12);
        match &copy.tracks[0].source {
            Source::Synth { notes, .. } => assert_eq!(notes[0][0].pitch, 40),
            _ => panic!(),
        }
        assert_eq!(copy.pattern_bars[0], 1);
    }

    #[test]
    fn long_songs_are_cut_into_patterns_that_repeat() {
        let mut p = Project::empty();
        p.apply(Command::AddTrack { sound: Sound::Kick }).unwrap();
        let kick = p.tracks[0].id;
        p.apply(Command::SetSteps { track: kick, pattern: 0, steps: "x...x...x...x...".into() }).unwrap();
        p.apply(Command::SetSteps { track: kick, pattern: 1, steps: "x.x.x.x.x.x.x.x.".into() }).unwrap();
        p.apply(Command::SetSongRow { track: kick, bar: 0, patterns: "AAAAAAAABBBBAAAA....AA".into() }).unwrap();
        let copy = import(&export(&p, What::Song).unwrap()).unwrap().project;
        assert_eq!(copy.song_bars(), 22);
        let row: String = copy.tracks[0].song[..24].iter().map(|c| c.map_or('.', |l| (b'A' + l as u8) as char)).collect();
        // Four-bar pieces: two the same, a different one, the first again, a silent one, a half-filled one.
        assert_eq!(row, "AAAAAAAABBBBAAAA....CC..");
        assert_eq!(copy.pattern_bars[..3], [4, 4, 4]);
    }
}
