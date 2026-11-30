import { invoke } from "@tauri-apps/api/core";

export type SoundId =
  | "kick"
  | "snare"
  | "clap"
  | "hat_closed"
  | "hat_open"
  | "tom"
  | "bass"
  | "bleep"
  | "deep_kick"
  | "hard_kick"
  | "rim"
  | "cowbell"
  | "crash"
  | "shaker"
  | "conga"
  | "zap"
  | "trap_snare"
  | "snap"
  | "ride"
  | "tambourine"
  | "clave"
  | "bongo"
  | "impact"
  | "tom_low"
  | "tom_high"
  | "timbale"
  | "triangle"
  | "sub_drop"
  | "riser";

export type Wave =
  | "saw"
  | "square"
  | "triangle"
  | "sine"
  | "pulse"
  | "organ"
  | "epiano"
  | "bell"
  | "cowbell"
  | "noise"
  | "string";
export type Scale =
  | "major"
  | "minor"
  | "pentatonic"
  | "minor_pentatonic"
  | "chromatic"
  | "phrygian"
  | "dorian"
  | "harmonic_minor"
  | "blues";

/** Synth controls. The knobs run from 0 to 1; `octave` from -2 to 2. */
export interface SynthParams {
  wave: Wave;
  brightness: number;
  attack: number;
  release: number;
  /** Detuned copies of the sound, for a wide, fat tone. */
  thickness: number;
  /** How quickly a held note dies away: 0 holds, 1 is a short pluck. */
  pluck: number;
  octave: number;
  /** Slide: above 0 the synth plays one note at a time and bends between notes. */
  glide: number;
  /** Squelch: how sharply the filter rings. */
  resonance: number;
  /** Bite: how far the filter jumps open at the start of each note. */
  bite: number;
  /** How long Bite takes to close; 0 follows Pluck. */
  bite_time: number;
  /** A pure tone an octave below every note. */
  sub: number;
  /** Hiss mixed into every note. */
  noise: number;
  /** One note at a time, without sliding. */
  mono: boolean;
}

/** A track's effects, each from 0 (off) to 1. */
export interface Fx {
  drive: number;
  echo: number;
  reverb: number;
  /** How far the track dips each time a kick drum hits. */
  pump: number;
  /** Bitcrusher: gritty and stepped. */
  crush: number;
  /** Removes lows (0 nothing, 1 a lot). */
  low_cut: number;
  /** Removes highs (0 nothing, 1 a lot). */
  high_cut: number;
  /** Bass and treble, -1 (less) to 1 (more). */
  bass: number;
  treble: number;
  /** Compressor: evens out loud and quiet. */
  squash: number;
  /** Chorus: thickens and widens. */
  chorus: number;
  /** The middle of the sound, -1 (less) to 1 (more). */
  mid: number;
  /** Flanger: a sweeping whoosh. */
  flanger: number;
  /** Phaser: a slow swirl. */
  phaser: number;
  /** Width: spreads the sound to the sides. */
  width: number;
}

/** A piano roll note. `pitch` is a MIDI note number; `start` and `length` are in steps. */
export interface Note {
  id: number;
  pitch: number;
  start: number;
  length: number;
  /** How hard the note is played, from 0 to 1. */
  velocity: number;
}

export interface DrumSource {
  kind: "drum";
  sound: SoundId;
  /** `steps[pattern][step]` is a hit type: see HIT_TYPES. 0 is off. */
  steps: number[][];
}

export interface SynthSource {
  kind: "synth";
  synth: SynthParams;
  /** `notes[pattern]` is that pattern's list of notes. */
  notes: Note[][];
  /** Set when an installed plugin plays this track instead of the built-in synth. */
  plugin?: PluginSlot | null;
}

/** An instrument plugin (VST3) playing a track. */
export interface PluginSlot {
  path: string;
  name: string;
  vendor: string;
  /** The plugin's own settings, kept with the song. Managed by the app. */
  state?: string;
}

/** A plugin installed on this computer. */
export interface PluginChoice {
  path: string;
  name: string;
  vendor: string;
  /** Plays notes (true) or changes other sounds (false). */
  instrument: boolean;
  has_window: boolean;
}

/** Keeps one thing about a track moving back and forth in time with the music. */
export interface Wobble {
  target: "off" | "volume" | "pan" | "filter";
  /** Length of one back-and-forth in steps (4 is a beat, 16 a bar). */
  steps: number;
  depth: number;
  shape: "smooth" | "ramp" | "chop";
}

export type SweepTarget =
  | "volume" | "pan" | "drive" | "echo" | "reverb" | "crush" | "low_cut" | "high_cut" | "bass" | "treble" | "chorus"
  | "mid" | "flanger" | "phaser" | "width";

/** Slides one setting from `from` to `to` between the starts of two song bars (counted from 0). */
export interface Sweep {
  what: SweepTarget;
  from_bar: number;
  until_bar: number;
  from: number;
  to: number;
}

export interface Track {
  id: number;
  name: string;
  volume: number;
  muted: boolean;
  /** While any track is soloed, only soloed tracks are heard. */
  solo: boolean;
  /** Left/right position: -1 is fully left, 0 the middle, 1 fully right. */
  pan: number;
  /** Pitch shift in semitones, -24 to 24. */
  tune: number;
  fx: Fx;
  /** An effect plugin this track's sound passes through, if any. */
  effect?: PluginSlot | null;
  /** How much of the sound comes from the effect plugin, 0 to 1; left out when it is all of it. */
  effect_amount?: number;
  /** Something that keeps moving back and forth; left out when off. */
  wobble?: Wobble;
  /** Settings that slide during parts of the song; left out when there are none. */
  sweeps?: Sweep[];
  source: DrumSource | SynthSource;
  /** Song grid row: the pattern this track plays in each bar, or null for silence. */
  song: (number | null)[];
}

/** Settings of the shared echo and reverb. */
export interface Mix {
  /** Gap between echo repeats, in sixteenth-note steps (1 to 8). */
  echo_steps: number;
  /** How much of each repeat feeds the next, 0 to 0.9. */
  echo_feedback: number;
  /** Size of the reverb's room, 0 to 1. */
  reverb_size: number;
  /** How bright the echo's repeats stay, 0 to 1. */
  echo_tone: number;
  /** Repeats a third sooner, for a triplet bounce. */
  echo_triplet: boolean;
  /** How bright the reverb's tail is, 0 to 1. */
  reverb_tone: number;
  /** The gap before the reverb starts, 0 to 1. */
  reverb_gap: number;
  /** How fast pumped tracks swell back after a kick, 0 to 1. */
  pump_speed: number;
}

/** Where playback is. `step` is -1 when stopped; `bar` is -1 unless the song is playing. */
export interface Playhead {
  step: number;
  bar: number;
}

export interface Project {
  bpm: number;
  /** Shuffle, 0 to 1: how late every second step is played. */
  swing: number;
  /** Human feel, 0 (machine-exact) to 1 (loose). */
  humanize?: number;
  /** Key of the song as a pitch class: 0 is C, 9 is A. */
  root: number;
  scale: Scale;
  /** Length of each pattern in bars: 1, 2 or 4. */
  pattern_bars: number[];
  /** Settings of the echo and reverb that every track can send sound to. */
  mix: Mix;
  tracks: Track[];
}

export interface SoundInfo {
  id: SoundId;
  label: string;
  /** The family it belongs to (Kicks, Percussion, ...), for grouping the list. */
  group: string;
}

/** Every change to the song is one of these, mirrored in src-tauri/src/project.rs. */
export type Command =
  | { type: "set_bpm"; bpm: number }
  | { type: "set_swing"; swing: number }
  | { type: "set_humanize"; amount: number }
  | { type: "set_plugin"; track: number; plugin: PluginSlot | null }
  | { type: "set_effect"; track: number; plugin: PluginSlot | null }
  | { type: "set_pattern_bars"; pattern: number; bars: number }
  | { type: "set_step_kind"; track: number; pattern: number; step: number; kind: number }
  | { type: "set_scale"; root: number; scale: Scale }
  | { type: "set_step"; track: number; pattern: number; step: number; on: boolean }
  | { type: "set_volume"; track: number; volume: number }
  | { type: "set_muted"; track: number; muted: boolean }
  | { type: "set_solo"; track: number; solo: boolean }
  | { type: "set_pan"; track: number; pan: number }
  | { type: "set_tune"; track: number; semitones: number }
  | { type: "rename_track"; track: number; name: string }
  | { type: "duplicate_track"; track: number }
  | { type: "move_track"; track: number; to: number }
  | { type: "set_mix"; mix: Mix }
  | { type: "set_fx"; track: number; fx: Fx }
  | { type: "set_effect_amount"; track: number; amount: number }
  | { type: "set_wobble"; track: number; wobble: Wobble }
  | { type: "set_sweeps"; track: number; sweeps: Sweep[] }
  | { type: "add_track"; sound: SoundId }
  | { type: "add_synth" }
  | { type: "remove_track"; track: number }
  | { type: "add_note"; track: number; pattern: number; pitch: number; start: number; length: number }
  | { type: "set_steps"; track: number; pattern: number; steps: string }
  | { type: "set_notes"; track: number; pattern: number; notes: { pitch: number; start: number; length: number; velocity?: number }[] }
  | {
      type: "move_note";
      track: number;
      pattern: number;
      note: number;
      pitch: number;
      start: number;
      length: number;
    }
  | { type: "remove_note"; track: number; pattern: number; note: number }
  | { type: "set_velocity"; track: number; pattern: number; note: number; velocity: number }
  | { type: "set_synth"; track: number; synth: SynthParams }
  | { type: "clear_pattern"; pattern: number }
  | { type: "copy_pattern"; from: number; to: number }
  | { type: "set_cell"; track: number; bar: number; pattern: number | null }
  | { type: "set_bar"; bar: number; pattern: number | null }
  | { type: "clear_song" };

/**
 * Sends a command. `replace` swaps in the project the engine sends back.
 * Commands sharing a `gesture` id (one drag) are undone together.
 */
export type Send = (command: Command, replace?: boolean, gesture?: number) => Promise<void>;

let gestureCount = 0;
let lastSlide = { key: "", id: 0, at: 0 };

/** A fresh id for one drag or paint stroke. */
export const newGesture = () => ++gestureCount;

/**
 * Gesture id for a slider: movements of the same control less than 0.7 s
 * apart count as one drag, so Undo puts it back where it started.
 */
export function slideGesture(key: string) {
  const now = Date.now();
  if (lastSlide.key !== key || now - lastSlide.at > 700) lastSlide.id = newGesture();
  lastSlide.key = key;
  lastSlide.at = now;
  return lastSlide.id;
}

export const STEPS = 16;
export const MIN_PITCH = 36;
export const MAX_PITCH = 84;
export const SONG_BARS = 64;

/** What a drum step can do. `kind` is the number stored in the song. */
export const HIT_TYPES = [
  { kind: 1, label: "Hit", mark: "", hint: "Hit: a normal hit." },
  { kind: 2, label: "Loud", mark: "", hint: "Loud: an accent, hit harder than the rest. Put these on the beats you want to feel." },
  { kind: 3, label: "Soft", mark: "", hint: "Soft: a quiet 'ghost' hit. A few between the main hits make a rhythm groove." },
  { kind: 4, label: "×2", mark: "2", hint: "Roll of two: two quick hits squeezed into one square." },
  { kind: 5, label: "×3", mark: "3", hint: "Roll of three: three quick hits in one square. The rattling hi-hats of trap." },
  { kind: 6, label: "×4", mark: "4", hint: "Roll of four: a very fast burst of four hits in one square." },
];

/** A genre starter song. */
export interface Template {
  id: string;
  label: string;
  about: string;
}
/** The eight pattern slots, with the colour each one has everywhere in the app. */
export const PATTERN_NAMES = ["A", "B", "C", "D", "E", "F", "G", "H"];
export const PATTERN_COLORS = [
  "#ff8787",
  "#ffa94d",
  "#ffd43b",
  "#8ce99a",
  "#38d9a9",
  "#74c0fc",
  "#b197fc",
  "#f783ac",
];

/** The built-in server AI assistants connect to: its address, or why it is off. */
export interface McpStatus {
  url: string | null;
  error: string | null;
}

export const mcpStatus = () => invoke<McpStatus>("mcp_status");
export const getProject = () => invoke<Project>("get_project");
export const listSounds = () => invoke<SoundInfo[]>("list_sounds");
export const audioError = () => invoke<string | null>("audio_error");
export const dispatch = (command: Command, gesture?: number) =>
  invoke<Project>("dispatch", { command, gesture: gesture ?? null });
/** Step back or forward once; null when there is nothing to undo or redo. */
export const undo = () => invoke<Project | null>("undo");
export const redo = () => invoke<Project | null>("redo");
/** Looks for installed plugins. Can take a few seconds with many installed. */
export const listPlugins = () => invoke<PluginChoice[]>("list_plugins");
/**
 * Opens a plugin's own window for a track: its effect plugin when `effect`
 * is true, otherwise the instrument plugin that plays it.
 */
export const openPluginWindow = (track: number, effect = false) =>
  invoke<void>("open_plugin_window", { track, effect });
export const listTemplates = () => invoke<Template[]>("list_templates");
/** Starts a genre starter song, or an empty song when no template is given. */
export const newProject = (template?: string) =>
  invoke<Project>("new_project", { template: template ?? null });
export const openProject = (path: string) => invoke<Project>("open_project", { path });
export const saveProject = (path: string) => invoke<void>("save_project", { path });
/** Starts from the top: the whole song, or `pattern` on repeat. */
export const play = (song: boolean, pattern: number, fromBar?: number | null, untilBar?: number | null) =>
  invoke<void>("play", { song, pattern, fromBar: fromBar ?? null, untilBar: untilBar ?? null });
/** Switches the repeating pattern without restarting playback. */
export const selectPattern = (pattern: number) => invoke<void>("select_pattern", { pattern });
export const stop = () => invoke<void>("stop");
export const preview = (sound: SoundId) => invoke<void>("preview", { sound });
export const previewNote = (track: number, pitch: number) =>
  invoke<void>("preview_note", { track, pitch });
/**
 * Saves the whole song, or `pattern` repeated `loops` times, as a sound file.
 * The file's ending picks the format (.wav, .mp3 or .flac). With `normalise`
 * it is made as loud as other music.
 */
export const exportWav = (path: string, song: boolean, pattern: number, loops: number, normalise = false) =>
  invoke<void>("export_wav", { path, song, pattern, loops, normalise });
/** How loud things are right now: one value per track in decibels, and the mix's recent peak (0 is the ceiling). */
export const levels = () => invoke<{ tracks: number[]; peak: number } | null>("levels");
/** A sampled instrument (a real piano, a choir…) found on this computer. */
export interface Instrument {
  name: string;
  /** The library it came in. */
  library: string;
  path: string;
  /** The lowest and highest note it can play (MIDI numbers). */
  low: number;
  high: number;
}
export const listInstruments = () => invoke<Instrument[]>("list_instruments");
/** Has a sampled instrument play a synth track. Returns the changed song. */
export const useInstrument = (track: number, path: string, fadeIn?: number, fadeOut?: number) =>
  invoke<Project>("use_instrument", { track, path, fadeIn: fadeIn ?? null, fadeOut: fadeOut ?? null });
/** A dated copy of the song, made automatically while working. */
export interface Backup {
  path: string;
  /** When it was made, in seconds since 1970. */
  made: number;
}
/** The song file the system asked the app to open (double-clicked, say), if one is waiting. */
export const takeOpenedFile = () => invoke<string | null>("take_opened_file");
/** The dated copies made while working, newest first. */
export const listBackups = () => invoke<Backup[]>("list_backups");
/** Says where live playing goes: a track (null: drum pads), the pattern on screen, and whether it is recorded. */
export const setLive = (track: number | null, pattern: number, record: boolean) =>
  invoke<void>("set_live", { track, pattern, record });
/** A key went down or came up. With `track`, plays that track instead of the one the keys are set to. */
export const liveNote = (pitch: number, velocity: number, down: boolean, track: number | null = null) =>
  invoke<void>("live_note", { pitch, velocity, down, track });
/** Names of the MIDI keyboards and pads that are plugged in. */
export const midiDevices = () => invoke<string[]>("midi_devices");
/** Writes the notes (not the sound) as a standard MIDI file. */
export const exportMidi = (path: string, song: boolean, pattern: number, loops: number) =>
  invoke<void>("export_midi", { path, song, pattern, loops });
/** Makes a new song out of a MIDI file. `remarks` says what did not fit. */
export const importMidi = (path: string) =>
  invoke<{ project: Project; remarks: string[] }>("import_midi", { path });
/** Writes one sound file per track into `folder`. Returns how many were written. */
export const exportTracks = (folder: string, song: boolean, pattern: number, loops: number, format: string) =>
  invoke<number>("export_tracks", { folder, song, pattern, loops, format });
