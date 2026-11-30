<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { ask, open, save } from "@tauri-apps/plugin-dialog";
  import * as api from "$lib/api";
  import { HIT_TYPES, PATTERN_COLORS, PATTERN_NAMES } from "$lib/api";
  import type {
    Command,
    DrumSource,
    McpStatus,
    PluginChoice,
    Playhead,
    Project,
    SoundId,
    SoundInfo,
    SynthSource,
    Template,
  } from "$lib/api";
  import SongView from "$lib/SongView.svelte";
  import { describe, hints } from "$lib/hints.svelte";
  import PianoRoll from "$lib/PianoRoll.svelte";
  import Movement from "$lib/Movement.svelte";
  import Tour from "$lib/Tour.svelte";
  import Glossary from "$lib/Glossary.svelte";
  import Icon from "$lib/Icon.svelte";
  import { fill } from "$lib/fill";
  import "@fontsource-variable/rubik";
  import "$lib/theme.css";

  const SYNTH_COLOR = "#3bc9db";
  /** The five rows of the logo, top to bottom. */
  const BRAND_COLORS = ["#3bc9db", "#74c0fc", "#b197fc", "#f783ac", "#ffa94d"];
  const SYNTH_HINT =
    "Synth: an instrument that plays notes, for melodies and chords. Click to open its piano roll below.";

  const COLORS: Record<SoundId, string> = {
    kick: "#ff6b6b",
    snare: "#ffa94d",
    clap: "#ffd43b",
    hat_closed: "#69db7c",
    hat_open: "#38d9a9",
    tom: "#4dabf7",
    bass: "#9775fa",
    bleep: "#f783ac",
    deep_kick: "#fa5252",
    hard_kick: "#e03131",
    rim: "#ffc078",
    cowbell: "#fcc419",
    crash: "#63e6be",
    shaker: "#a9e34b",
    conga: "#74c0fc",
    zap: "#da77f2",
    trap_snare: "#ff922b",
    snap: "#ffe066",
    ride: "#96f2d7",
    tambourine: "#c0eb75",
    clave: "#ffd8a8",
    bongo: "#4dabf7",
    impact: "#c92a2a",
    tom_low: "#339af0",
    tom_high: "#74c0fc",
    timbale: "#ffc9c9",
    triangle: "#b2f2bb",
    sub_drop: "#862e9c",
    riser: "#e599f7",
  };

  const SOUND_HINTS: Record<SoundId, string> = {
    kick: "Kick: the deep thump. It is the heartbeat of most dance music.",
    snare: "Snare: the sharp crack that answers the kick.",
    clap: "Clap: like a room of people clapping once. Great on beats 2 and 4.",
    hat_closed: "Hi-hat: a short tick that keeps the rhythm moving.",
    hat_open: "Open hat: a longer, splashy tick. Try it between the kicks.",
    tom: "Tom: a round, bouncy drum for fills.",
    bass: "Bass: a low, plucky note that adds weight under the drums.",
    bleep: "Bleep: a tiny video-game beep for decoration.",
    deep_kick: "Deep kick: a long, low boom you feel in your chest. The sound of hip-hop and trap.",
    hard_kick: "Hard kick: a kick pushed until it growls. Made for techno.",
    rim: "Rim click: a dry little tick, like tapping the edge of a drum.",
    cowbell: "Cowbell: a hollow metal clonk. A little goes a long way.",
    crash: "Crash: a big splashy cymbal. Put one at the start of a new section.",
    shaker: "Shaker: a soft, sandy rattle that adds movement between the beats.",
    conga: "Conga: a hand drum with a warm, round tone.",
    zap: "Zap: a laser sound that drops quickly in pitch.",
    trap_snare: "Trap snare: short, bright and snappy. Usually just once per bar, on the third beat.",
    snap: "Finger snap: a light click that works alone or on top of a clap.",
    ride: "Ride: a cymbal that pings and rings. Steady hits keep time in rock, jazz and drum & bass.",
    tambourine: "Tambourine: bright jingles that add sparkle between the beats.",
    clave: "Clave: two wooden sticks clicked together. The heartbeat of Latin and Afro rhythms.",
    bongo: "Bongo: a small, high hand drum.",
    impact: "Impact: a huge, deep boom. Use it once to announce a new section.",
    tom_low: "Low tom: a deep, round drum. Great for rolling fills together with the other toms.",
    tom_high: "High tom: a small, bright drum for fills.",
    timbale: "Timbale: a tight, ringing metal drum from Latin music.",
    triangle: "Triangle: a high, shimmering ting that rings on.",
    sub_drop: "Sub drop: a very deep tone that falls away. Put one where the beat comes crashing back in.",
    riser: "Riser: two seconds of hiss that swells and then stops dead. Start it half a bar before a big change to build tension.",
  };

  let project = $state<Project | null>(null);
  let sounds = $state<SoundInfo[]>([]);
  let playing = $state(false);
  /** Step currently sounding (-1 when stopped) and, when the song plays, its bar. */
  let playhead = $state(-1);
  let bar = $state(-1);
  /** Pattern view edits one pattern on repeat; Song view arranges patterns into a song. */
  let view = $state<"pattern" | "song">("pattern");
  /** The pattern being edited, which is also the one painted in the Song view. */
  let pattern = $state(0);
  /** Length of the pattern being edited, in bars (1, 2 or 4). */
  const bars = $derived(project?.pattern_bars[pattern] ?? 1);
  /** Long patterns are edited one bar at a time; this is the bar on screen. */
  let page = $state(0);
  const shownPage = $derived(Math.min(page, bars - 1));
  const offset = $derived(shownPage * 16);
  /** While playing, the view follows the music until you pick a bar yourself. */
  let follow = $state(true);
  $effect(() => {
    if (playing && follow && view === "pattern" && playhead >= 0) page = Math.floor(playhead / 16);
  });
  /** Which patterns have anything in them, to mark them in the picker. */
  const used = $derived(
    PATTERN_NAMES.map((_, i) =>
      (project?.tracks ?? []).some((t) =>
        t.source.kind === "drum" ? t.source.steps[i].some((k) => k > 0) : t.source.notes[i].length > 0,
      ),
    ),
  );
  /** Id of the synth track open in the piano roll, if any. */
  let selected = $state<number | null>(null);
  const selectedIndex = $derived(
    project ? project.tracks.findIndex((t) => t.id === selected && t.source.kind === "synth") : -1,
  );
  let notice = $state<{ text: string; bad: boolean } | null>(null);
  /** Sampled instruments (real pianos, choirs…) found on this computer. */
  let sampled = $state<api.Instrument[]>([]);
  /** MIDI keyboards and pads that are plugged in. */
  let keyboards = $state<string[]>([]);
  let adding = $state(false);
  let exporting = $state(false);
  let loops = $state(4);
  /** Connection details for AI assistants, shown in the AI panel. */
  let mcp = $state<McpStatus | null>(null);
  let showAi = $state(false);
  const mcpCommand = $derived(mcp?.url ? `claude mcp add --transport http stepple ${mcp.url}` : "");
  /** Id of the track whose effects are showing, if any. */
  let fxOpen = $state<number | null>(null);
  /** Sound families in the order they first appear, for the grouped "Add a sound" menu. */
  const soundGroups = $derived([...new Set(sounds.map((s) => s.group))]);
  /** Instrument and effect plugins installed on this computer. */
  let plugins = $state<PluginChoice[]>([]);
  /** Whether exports are made as loud as other music. */
  let matchLoudness = $state(true);
  /** The tone and character effects, beyond the first four, in the order they are shown. */
  const MORE_FX: { key: keyof api.Fx; label: string; min: number; hint: string }[] = [
    { key: "low_cut", label: "Low cut", min: 0, hint: "Low cut: takes away the deep, boomy part of this sound. Use it on hats, claps and pads so they don't muddy the bass and kick." },
    { key: "high_cut", label: "High cut", min: 0, hint: "High cut: takes away the bright, sharp part, like hearing it through a wall. Good for pushing a sound into the background." },
    { key: "bass", label: "Bass", min: -1, hint: "Bass: more or less of the low end, like the bass knob on a stereo. The middle leaves it as it is; double-click to reset." },
    { key: "mid", label: "Middle", min: -1, hint: "Middle: more or less of the middle of the sound, where voices, snares and guitars live. Turn it up to bring a sound forward, down to tuck it behind others; double-click to reset." },
    { key: "treble", label: "Treble", min: -1, hint: "Treble: more or less of the bright top end, like the treble knob on a stereo. The middle leaves it as it is; double-click to reset." },
    { key: "squash", label: "Squash", min: 0, hint: "Squash (compressor): turns the loud moments down and everything else up, so the sound is fuller, punchier and more even." },
    { key: "chorus", label: "Chorus", min: 0, hint: "Chorus: adds a slightly wobbly copy, so one sound seems like several playing together, and spreads it between your speakers." },
    { key: "phaser", label: "Phaser", min: 0, hint: "Phaser: a slow, hollow swirl that drifts through the sound, like it is turning in space. Lovely on pads, keys and guitars." },
    { key: "flanger", label: "Flanger", min: 0, hint: "Flanger: a sweeping whoosh, like a jet plane passing overhead. Dramatic on hi-hats, noise and whole drum fills." },
    { key: "width", label: "Width", min: 0, hint: "Width: spreads the sound out to the sides, wider than your speakers seem to be. Keep it off the kick and bass, which belong in the middle." },
    { key: "crush", label: "Crush", min: 0, hint: "Crush (bitcrusher): makes the sound rough and stepped, like an old video game or a cheap sampler." },
  ];

  /** Where Play starts in the Song view, and (if set) the bar it repeats up to. */
  let songStart = $state<number | null>(null);
  let songUntil = $state<number | null>(null);
  /** Whether the echo and reverb settings are showing. */
  let showMix = $state(false);

  function setMix(change: Partial<api.Mix>) {
    if (!project) return;
    Object.assign(project.mix, change);
    send({ type: "set_mix", mix: { ...project.mix } }, false, api.slideGesture("mix"));
  }

  /** Installed plugins that change a sound rather than play notes. */
  const effectPlugins = $derived(plugins.filter((p) => !p.instrument));

  /** Runs a track through an effect plugin (by its path), or removes it (""). */
  function chooseEffect(track: number, path: string) {
    const choice = effectPlugins.find((c) => c.path === path);
    const plugin = choice ? { path: choice.path, name: choice.name, vendor: choice.vendor } : null;
    if (path && !plugin) return; // the "not installed" entry: nothing to switch to
    send({ type: "set_effect", track, plugin }, true);
  }

  /** Genre starter songs, and whether the New menu is open. */
  let templates = $state<Template[]>([]);
  let showNew = $state(false);
  /** The hit type that clicking a square paints (see HIT_TYPES). */
  let hit = $state(1);
  /** What a drag across the squares is painting: a hit type, 0 to erase, or null when not dragging. */
  let painting: number | null = null;
  /** One paint stroke across the squares is one undo step. */
  let stroke = 0;
  /** The song file this session was opened from or saved to, if any. */
  /** Small things the app remembers between sessions, kept by the window itself. */
  function recall(key: string): string | null {
    try {
      return localStorage.getItem(`stepple.${key}`);
    } catch {
      return null;
    }
  }
  function keep(key: string, value: string | null) {
    try {
      if (value === null) localStorage.removeItem(`stepple.${key}`);
      else localStorage.setItem(`stepple.${key}`, value);
    } catch {
      // Not being able to remember is not worth bothering anyone about.
    }
  }

  /** The song file being worked on, remembered across restarts. */
  let filePath = $state<string | null>(recall("file"));
  /**
   * Whether there may be work that is not in a song file. Starts true because
   * the app restores your last session, which may never have been saved.
   */
  let unsaved = $state(recall("file") === null || recall("unsaved") !== "no");
  $effect(() => keep("file", filePath));
  $effect(() => keep("unsaved", unsaved ? "yes" : "no"));

  /** Song files opened or saved lately, newest first. */
  let recent = $state<string[]>(JSON.parse(recall("recent") ?? "[]"));
  function remember(path: string) {
    recent = [path, ...recent.filter((p) => p !== path)].slice(0, 8);
    keep("recent", JSON.stringify(recent));
  }
  let showRecent = $state(false);
  let backups = $state<api.Backup[]>([]);
  async function toggleRecent() {
    showRecent = !showRecent;
    showNew = showAi = showHelp = false;
    if (showRecent) backups = await api.listBackups();
  }
  const baseName = (path: string) => path.split(/[\\/]/).pop()!;
  const folderOf = (path: string) => path.split(/[\\/]/).slice(-2, -1)[0] ?? "";

  /** Opens a song file by its place on disk. A backup opens as an unnamed song. */
  async function openPath(path: string, backup = false) {
    if (!(await okToReplace(backup ? "Go back to this copy" : "Open this song"))) return;
    try {
      show(await api.openProject(path));
      showRecent = false;
      filePath = backup ? null : path;
      unsaved = backup;
      if (!backup) remember(path);
      else say("This is the copy from then. Undo brings back what you had.");
    } catch (e) {
      say(String(e), true);
      if (!backup) {
        recent = recent.filter((p) => p !== path);
        keep("recent", JSON.stringify(recent));
      }
    }
  }

  let showHelp = $state(false);
  /** The guided tour shows by itself the very first time. */
  let touring = $state(recall("toured") === null);
  function endTour() {
    touring = false;
    keep("toured", "yes");
  }

  /** The look: light, dark, or whatever the computer itself is set to. */
  type Theme = "auto" | "light" | "dark";
  let theme = $state<Theme>((["auto", "light", "dark"] as const).find((t) => t === recall("theme")) ?? "auto");
  let systemDark = $state(typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)").matches : true);
  $effect(() => {
    document.documentElement.dataset.theme = theme === "auto" ? (systemDark ? "dark" : "light") : theme;
    keep("theme", theme);
  });
  const THEME_NAMES: Record<Theme, string> = { auto: "Auto", light: "Light", dark: "Dark" };
  const nextTheme = (now: Theme): Theme => (now === "auto" ? "light" : now === "light" ? "dark" : "auto");

  /** How loud each row and the whole mix are right now, for the meters. */
  let meters = $state<{ tracks: number[]; peak: number }>({ tracks: [], peak: -120 });
  /** A level in decibels as a share of the meter: -54 dB or less is empty, 0 dB is full. */
  const meter = (db: number | undefined) => Math.max(0, Math.min(1, ((db ?? -120) + 54) / 54));
  const fileName = $derived(filePath ? filePath.split(/[\\/]/).pop()! : "Untitled song");
  const SONG_FILES = [{ name: "Stepple song", extensions: ["stepple"] }];
  // Songs used to end in .song; those still open.
  const OPEN_FILES = [{ name: "Song or MIDI file", extensions: ["stepple", "song", "mid", "midi"] }];
  const hasOldEnding = (path: string) => /\.song$/i.test(path);
  const isMidi = (path: string) => /\.midi?$/i.test(path);

  /** Whether playing along is written into the pattern. */
  let recording = $state(false);
  /** How many octaves the computer-keyboard piano is moved up or down. */
  let keyOctave = $state(0);
  /** Keys that are down: the key's code to what it plays. */
  const keysDown = new Map<string, { pitch: number; track: number | null }>();
  /** The home row is the white keys, the row above the black ones, like a piano. */
  const PIANO_KEYS: Record<string, number> = {
    KeyA: 0, KeyW: 1, KeyS: 2, KeyE: 3, KeyD: 4, KeyF: 5, KeyT: 6, KeyG: 7, KeyY: 8,
    KeyH: 9, KeyU: 10, KeyJ: 11, KeyK: 12, KeyO: 13, KeyL: 14, KeyP: 15, Semicolon: 16,
  };
  const PAD_KEYS = ["Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0"];

  // Tell the engine where keyboard playing goes whenever that changes.
  $effect(() => {
    api.setLive(selectedIndex >= 0 ? selected : null, pattern, recording && view === "pattern");
  });

  /** What a key on the computer keyboard plays, if anything. */
  function keyNote(code: string): { pitch: number; track: number | null } | null {
    if (code in PIANO_KEYS && selectedIndex >= 0) {
      return { pitch: 48 + 12 * keyOctave + PIANO_KEYS[code], track: null };
    }
    const pad = PAD_KEYS.indexOf(code);
    const track = pad >= 0 ? project?.tracks[pad] : undefined;
    // The number keys are drum pads: 1 hits the first row, 2 the second, and so on.
    return track?.source.kind === "drum" ? { pitch: 36 + pad, track: track.id } : null;
  }

  function onKeyUp(e: KeyboardEvent) {
    const held = keysDown.get(e.code);
    if (!held) return;
    keysDown.delete(e.code);
    api.liveNote(held.pitch, 0, false, held.track);
  }

  /** Lets go of everything, for when the window loses the keyboard mid-note. */
  function releaseKeys() {
    for (const held of keysDown.values()) api.liveNote(held.pitch, 0, false, held.track);
    keysDown.clear();
  }

  async function toggleRecording() {
    recording = !recording;
    if (recording && !playing && view === "pattern") await togglePlay();
  }
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;

  function say(text: string, bad = false) {
    notice = { text, bad };
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), bad ? 6000 : 3000);
  }

  /** Sends a change to the engine. The screen was already updated by the caller. */
  async function send(command: Command, replace = false, gesture?: number) {
    unsaved = true;
    try {
      const next = await api.dispatch(command, gesture);
      if (replace) project = next;
    } catch (e) {
      say(String(e), true);
      project = await api.getProject();
    }
  }

  function setStep(track: number, src: DrumSource, step: number, kind: number) {
    if (src.steps[pattern][step] === kind) return;
    src.steps[pattern][step] = kind;
    send({ type: "set_step_kind", track, pattern, step, kind }, false, stroke);
  }

  /** Rhythms that suit each family of drum sound, one bar each (x hit, X loud, o soft, 2/3 rolls). */
  const BEATS: Record<string, string[]> = {
    Kicks: ["x...x...x...x...", "x.....x...x.....", "x..x..x...x..x..", "x.......x.x.....", "x...x...x..x..x.", "x..x....x..x...."],
    "Snares and claps": ["....x.......x...", "....x.......x..x", "....x..o....x...", "........x.......", "....x.....o.x.o."],
    "Hats and cymbals": ["x.x.x.x.x.x.x.x.", "..x...x...x...x.", "xoxoxoxoxoxoxoxo", "x.x.x.x.x.3.x.x.", "x.xxx.xxx.xxx.xx", "o.x.o.x.o.x.o.xo"],
    Percussion: ["...x..x....x.o..", "x..x..x..x..x...", "..x..x....x..x..", "......x.......xo", "x.....o..x......"],
    Extras: ["x...............", "..........x.....", "x.......x.......", "...x......x....."],
  };

  /** Fills a drum row with a rhythm that suits its sound. Click again for another; Undo brings back the old one. */
  function surpriseBeat(track: Project["tracks"][number]) {
    if (!project || track.source.kind !== "drum") return;
    const sound = track.source.sound;
    const family = sounds.find((s) => s.id === sound)?.group ?? "Percussion";
    const choices = BEATS[family] ?? BEATS.Percussion;
    const bars = project.pattern_bars[pattern];
    const now = track.source.steps[pattern].map((k) => ".xXo234"[k] ?? ".").join("");
    let steps = now;
    // Long patterns get the same bar repeated, with one bar swapped for a variation.
    for (let tries = 0; tries < 8 && steps === now; tries++) {
      const main = choices[Math.floor(Math.random() * choices.length)];
      const other = choices[Math.floor(Math.random() * choices.length)];
      steps = Array.from({ length: bars }, (_, bar) => (bars > 1 && bar === bars - 1 ? other : main)).join("");
    }
    send({ type: "set_steps", track: track.id, pattern, steps }, true);
  }

  function setHumanize(value: number) {
    if (!project) return;
    project.humanize = value;
    send({ type: "set_humanize", amount: value }, false, api.slideGesture("humanize"));
  }

  function setSwing(value: number) {
    if (!project) return;
    project.swing = value;
    send({ type: "set_swing", swing: value }, false, api.slideGesture("swing"));
  }

  function setFx(track: Project["tracks"][number], change: Partial<api.Fx>) {
    Object.assign(track.fx, change);
    send({ type: "set_fx", track: track.id, fx: { ...track.fx } }, false, api.slideGesture(`fx-${track.id}`));
  }

  function setWobble(track: Project["tracks"][number], wobble: api.Wobble) {
    track.wobble = wobble;
    send({ type: "set_wobble", track: track.id, wobble }, false, api.slideGesture(`wobble-${track.id}`));
  }

  function setSweeps(track: Project["tracks"][number], sweeps: api.Sweep[]) {
    track.sweeps = sweeps;
    send({ type: "set_sweeps", track: track.id, sweeps }, false, api.slideGesture(`sweeps-${track.id}`));
  }

  /** Where a note sits in a synth row's small preview, as CSS percentages. */
  function miniNote(src: SynthSource, pitch: number) {
    const pitches = src.notes[pattern].map((n) => n.pitch);
    const low = Math.min(...pitches);
    const span = Math.max(1, Math.max(...pitches) - low);
    return 80 - ((pitch - low) / span) * 70;
  }

  async function addSynth() {
    adding = false;
    await send({ type: "add_synth" }, true);
    const last = project?.tracks.at(-1);
    if (last?.source.kind === "synth") selected = last.id;
  }

  function setBpm(value: number) {
    if (!project || Number.isNaN(value)) return;
    project.bpm = Math.min(240, Math.max(40, Math.round(value)));
    send({ type: "set_bpm", bpm: project.bpm }, false, api.slideGesture("bpm"));
  }

  function choosePattern(index: number) {
    pattern = index;
    if (playing && view === "pattern") api.selectPattern(index);
  }

  async function chooseView(next: "pattern" | "song") {
    if (view === next) return;
    view = next;
    // Playback follows the view: one pattern on repeat, or the whole song.
    if (playing) await api.play(view === "song", pattern, songStart, songUntil).catch((e) => say(String(e), true));
  }

  async function copyPattern(to: number) {
    await send({ type: "copy_pattern", from: pattern, to }, true);
    say(`Copied pattern ${PATTERN_NAMES[pattern]} to ${PATTERN_NAMES[to]}. You are now editing ${PATTERN_NAMES[to]}.`);
    choosePattern(to);
  }

  async function togglePlay() {
    try {
      if (playing) {
        await api.stop();
        playhead = -1;
        bar = -1;
      } else {
        follow = true;
        await api.play(view === "song", pattern, songStart, songUntil);
      }
      playing = !playing;
    } catch (e) {
      say(String(e), true);
    }
  }

  async function exportSong() {
    if (exporting) return;
    const path = await save({
      defaultPath: view === "song" ? "my-song.mp3" : "my-beat.mp3",
      filters: [
        { name: "MP3 (small, plays everywhere)", extensions: ["mp3"] },
        { name: "WAV (full quality, large)", extensions: ["wav"] },
        { name: "FLAC (full quality, smaller)", extensions: ["flac"] },
        { name: "MIDI (the notes only, for other music apps)", extensions: ["mid"] },
      ],
    });
    if (!path) return;
    exporting = true;
    try {
      if (isMidi(path)) {
        await api.exportMidi(path, view === "song", pattern, loops);
        say("Saved the notes as a MIDI file.");
        return;
      }
      await api.exportWav(path, view === "song", pattern, loops, matchLoudness);
      say(view === "song" ? "Saved your song as a sound file." : "Saved your beat as a sound file.");
    } catch (e) {
      say(`Could not save: ${e}`, true);
    } finally {
      exporting = false;
    }
  }

  /** One sound file per track, into a folder the user picks. */
  async function exportTracks() {
    if (exporting) return;
    const folder = await open({ directory: true, multiple: false, title: "Choose a folder for the track files" });
    if (!folder) return;
    exporting = true;
    try {
      const count = await api.exportTracks(folder, view === "song", pattern, loops, "wav");
      say(`Saved ${count} track files.`);
    } catch (e) {
      say(`Could not save: ${e}`, true);
    } finally {
      exporting = false;
    }
  }

  /** Shows a song that replaced the current one (undo, redo, new, open). */
  function show(next: Project) {
    project = next;
    if (selectedIndex < 0) {
      selected = next.tracks.find((t) => t.source.kind === "synth")?.id ?? null;
    }
  }

  async function undo() {
    const previous = await api.undo();
    if (!previous) return say("Nothing to undo.");
    unsaved = true;
    show(previous);
  }

  async function redo() {
    const next = await api.redo();
    if (!next) return say("Nothing to redo.");
    unsaved = true;
    show(next);
  }

  /** Asks before throwing away work that is not in a song file. */
  async function okToReplace(action: string) {
    if (!unsaved) return true;
    return ask("Anything you have not saved to a song file will be lost.", {
      title: `${action}?`,
      kind: "warning",
      okLabel: action,
      cancelLabel: "Cancel",
    });
  }

  async function newSong(template?: string) {
    if (!(await okToReplace("Start a new song"))) return;
    showNew = false;
    show(await api.newProject(template));
    filePath = null;
    unsaved = false;
    pattern = 0;
    if (playing && view === "pattern") api.selectPattern(0);
  }

  async function openSong() {
    if (!(await okToReplace("Open another song"))) return;
    const path = await open({ multiple: false, directory: false, filters: OPEN_FILES });
    if (path) await openFile(path);
  }

  /** Opens a song the system handed over, such as one double-clicked in Finder. */
  async function openHandedOver() {
    const path = await api.takeOpenedFile();
    if (!path || path === filePath) return;
    if (await okToReplace(`Open ${baseName(path)}`)) await openFile(path);
  }

  /** Opens a song or MIDI file, without asking about unsaved work. */
  async function openFile(path: string) {
    try {
      if (isMidi(path)) {
        const { project: made, remarks } = await api.importMidi(path);
        show(made);
        filePath = null;
        unsaved = true;
        say(["Made a song from the MIDI file.", ...remarks].join(" "), remarks.length > 0);
        return;
      }
      show(await api.openProject(path));
      filePath = path;
      unsaved = false;
      remember(path);
    } catch (e) {
      say(String(e), true);
    }
  }

  async function saveSong(choosePlace = false) {
    let path = filePath;
    // A song with the old ending is saved again under the new one.
    if (!path || choosePlace || hasOldEnding(path)) {
      const suggested = filePath?.replace(/\.song$/i, ".stepple") ?? "my-song.stepple";
      path = await save({ defaultPath: suggested, filters: SONG_FILES });
      if (!path) return;
    }
    try {
      await api.saveProject(path);
      filePath = path;
      unsaved = false;
      remember(path);
      say("Saved.");
    } catch (e) {
      say(String(e), true);
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey) {
      const key = e.key.toLowerCase();
      const action =
        key === "z" ? (e.shiftKey ? redo : undo)
        : key === "y" ? redo
        : key === "s" ? () => saveSong(e.shiftKey)
        : key === "o" ? openSong
        : key === "n" ? () => (showNew = !showNew)
        : null;
      if (action) {
        e.preventDefault();
        action();
      }
      return;
    }
    const target = e.target as HTMLElement;
    const typing = target.tagName === "INPUT" || target.tagName === "SELECT" || target.tagName === "TEXTAREA";
    if (e.code === "Space" && !typing) {
      e.preventDefault();
      togglePlay();
      return;
    }
    if (typing || e.altKey || e.repeat) return;
    if (e.code === "KeyZ" || e.code === "KeyX") {
      keyOctave = Math.max(-1, Math.min(2, keyOctave + (e.code === "KeyX" ? 1 : -1)));
      say(`Keyboard piano: octave ${keyOctave + 3}`);
      return;
    }
    const note = keyNote(e.code);
    if (note && !keysDown.has(e.code)) {
      e.preventDefault();
      keysDown.set(e.code, note);
      api.liveNote(note.pitch, 0.8, true, note.track);
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      say("Copied.");
    } catch {
      say("Could not copy. Select the text and copy it by hand.", true);
    }
  }

  onMount(() => {
    const unlisteners: (() => void)[] = [];
    let unlisten: (() => void) | undefined;
    (async () => {
      mcp = await api.mcpStatus();
      // Looking for plugins can take a while, so it must not hold up the rest.
      api.listPlugins().then((found) => (plugins = found), () => {});
      api.listInstruments().then((found) => (sampled = found), () => {});
      templates = await api.listTemplates();
      keyboards = await api.midiDevices();
      // The meters: ask the engine how loud things are, a dozen times a second.
      const metering = setInterval(async () => {
        const now = await api.levels().catch(() => null);
        if (now) meters = now;
      }, 80);
      unlisteners.push(() => clearInterval(metering));
      if (typeof matchMedia === "function") {
        const scheme = matchMedia("(prefers-color-scheme: dark)");
        const follow = (e: MediaQueryListEvent) => (systemDark = e.matches);
        scheme.addEventListener("change", follow);
        unlisteners.push(() => scheme.removeEventListener("change", follow));
      }
      // An AI assistant changed the song or pressed play: show it straight away.
      unlisteners.push(
        await listen<Project>("project-changed", (e) => {
          unsaved = true;
          show(e.payload);
        }),
        await listen<string>("plugin-problem", (e) => say(e.payload, true)),
        await listen<string[]>("midi-devices", (e) => {
          say(e.payload.length > keyboards.length ? `Keyboard connected: ${e.payload.at(-1)}` : "A keyboard was unplugged.");
          keyboards = e.payload;
        }),
        await listen<boolean>("mcp-playing", (e) => {
          playing = e.payload;
          if (!playing) {
            playhead = -1;
            bar = -1;
          }
        }),
      );
      [project, sounds] = await Promise.all([api.getProject(), api.listSounds()]);
      selected = project.tracks.find((t) => t.source.kind === "synth")?.id ?? null;
      const problem = await api.audioError();
      if (problem) say(`No sound: ${problem}`, true);
      // A song may have been double-clicked to start the app, or later on.
      unlisteners.push(await listen("open-file", openHandedOver));
      await openHandedOver();
      unlisten = await listen<Playhead>("playhead", (e) => {
        playhead = e.payload.step;
        bar = e.payload.bar;
      });
    })();
    return () => {
      unlisten?.();
      unlisteners.forEach((stop) => stop());
    };
  });
</script>

<svelte:window onkeydown={onKey} onkeyup={onKeyUp} onblur={releaseKeys} onpointerup={() => (painting = null)} />

<main>
  <div class="filebar">
    <span class="brand">
      <svg width="13" height="21" viewBox="0 0 13 21" aria-hidden="true">
        {#each ["111", "100", "111", "001", "111"] as row, y}
          {#each row as cell, x}
            {#if cell === "1"}
              <rect x={x * 4.5} y={y * 4.5} width="3.6" height="3.6" rx="1" fill={BRAND_COLORS[y]} />
            {/if}
          {/each}
        {/each}
      </svg>
      Stepple
    </span>
    <button
      class="flat"
      class:active={showNew}
      aria-expanded={showNew}
      onclick={() => {
        showNew = !showNew;
        showAi = false;
      }}
      use:describe={"Start a new song: empty, or from a ready-made beat in a style you like."}
    >
      New
    </button>
    <button class="flat" onclick={openSong} use:describe={"Open a song file you saved earlier, or a MIDI file from another music program."}>Open</button>
    <button
      class="flat"
      class:active={showRecent}
      aria-expanded={showRecent}
      onclick={toggleRecent}
      use:describe={"Songs you worked on lately, and the copies the app quietly keeps every few minutes in case you want to go back."}
    >
      Recent
    </button>
    <button
      class="flat"
      onclick={() => saveSong()}
      use:describe={"Save your song to a file you can back up, copy or share. Your work is also kept automatically between sessions."}
    >
      Save
    </button>
    <button
      class="flat"
      onclick={() => saveSong(true)}
      use:describe={"Save a copy under a new name and keep working on the copy."}
    >
      Save as…
    </button>
    <span class="divider"></span>
    <button class="flat" onclick={undo} use:describe={"Undo: take back your last change. You can go back many steps."}>
      <Icon name="undo" /> Undo
    </button>
    <button class="flat" onclick={redo} use:describe={"Redo: bring back what you just undid."}>
      <Icon name="redo" /> Redo
    </button>
    <span class="divider"></span>
    <button
      class="flat"
      class:active={showAi}
      aria-expanded={showAi}
      onclick={() => {
        showAi = !showAi;
        showNew = false;
      }}
      use:describe={"Let an AI assistant such as Claude build or change your song. You watch it happen here, and Undo takes back anything it did."}
    >
      <Icon name="assistant" /> AI
    </button>
    <button
      class:active={showMix}
      aria-expanded={showMix}
      onclick={() => (showMix = !showMix)}
      use:describe={"Echo and Space settings: how the echo and the room sound for the whole song. Each row's Echo and Space knobs decide how much of it goes there."}
    >
      Echo &amp; Space
    </button>
    <div class="spacer"></div>
    <button
      class="flat"
      class:active={showHelp}
      aria-expanded={showHelp}
      onclick={() => {
        showHelp = !showHelp;
        showNew = showAi = showRecent = false;
      }}
      use:describe={"Help: take the guided tour again, or look up what a music word means."}
    >
      Help
    </button>
    <button
      class="flat"
      onclick={() => (theme = nextTheme(theme))}
      use:describe={"The look of the app: Auto follows your computer's own light or dark setting; click to switch to Light, Dark, and back to Auto."}
    >
      Look: {THEME_NAMES[theme]}
    </button>
    <span class="filename" use:describe={"The song you are working on. Your work is kept automatically when you close the app; saving makes a file of it."}>
      {fileName}{unsaved ? " · not saved to a file" : ""}
    </span>
  </div>

  {#if showRecent}
    <aside class="ai">
      <div class="ai-text wide lists">
        <div>
          <strong>Recent songs</strong>
          {#each recent as path}
            <button class="quiet entry" onclick={() => openPath(path)} title={path}>
              <b>{baseName(path)}</b>
              <span>{folderOf(path)}</span>
            </button>
          {:else}
            <p>Songs you save or open will be listed here.</p>
          {/each}
        </div>
        <div>
          <strong>Go back in time</strong>
          <p>While you work, a copy is kept every few minutes. Opening one can be undone.</p>
          <div class="backups">
            {#each backups as backup}
              <button class="quiet" onclick={() => openPath(backup.path, true)}>
                {new Date(backup.made * 1000).toLocaleString(undefined, { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}
              </button>
            {:else}
              <p>No copies yet. The first appears after a few minutes of work.</p>
            {/each}
          </div>
        </div>
      </div>
      <button class="close flat" aria-label="Close" onclick={() => (showRecent = false)}><Icon name="close" /></button>
    </aside>
  {/if}

  {#if showHelp}
    <aside class="ai">
      <div class="ai-text wide">
        <div class="helphead">
          <strong>Help</strong>
          <button
            class="tint"
            style:--tint="var(--cyan)"
            onclick={() => {
              showHelp = false;
              touring = true;
            }}
          >
            Take the tour
          </button>
          <span class="fine">Tip: rest your mouse on anything to read what it does.</span>
        </div>
        <p class="label">What does that word mean?</p>
        <Glossary />
      </div>
      <button class="close flat" aria-label="Close" onclick={() => (showHelp = false)}><Icon name="close" /></button>
    </aside>
  {/if}

  {#if touring && project}
    <Tour {playing} done={endTour} />
  {/if}

  {#if showNew}
    <aside class="ai">
      <div class="ai-text wide">
        <strong>Start a new song</strong>
        <p>Pick a style to start from a ready-made 8-bar beat you can change, or start empty.</p>
        <div class="starters">
          <button onclick={() => newSong()} use:describe={"An empty song with a kick, snare, hi-hat, clap and a synth, ready to fill in."}>
            <b>Empty song</b>
            <span>A blank grid with a few basic sounds.</span>
          </button>
          {#each templates as template}
            <button onclick={() => newSong(template.id)} use:describe={`${template.label}: ${template.about}`}>
              <b>{template.label}</b>
              <span>{template.about}</span>
            </button>
          {/each}
        </div>
      </div>
      <button class="close flat" aria-label="Close" onclick={() => (showNew = false)}><Icon name="close" /></button>
    </aside>
  {/if}

  {#if showMix && project}
    <aside class="ai">
      <div class="ai-text wide">
        <strong>Echo and Space for the whole song</strong>
        <div class="mixline">
          <label use:describe={"Echo time: how long after a sound its repeat comes back, measured in steps of the grid. Shorter is busier; longer leaves more room."}>
            Echo repeats every
            <select
              aria-label="Echo time"
              value={project.mix.echo_steps}
              onchange={(e) => setMix({ echo_steps: Number(e.currentTarget.value) })}
            >
              <option value={1}>1 step (very fast)</option>
              <option value={2}>2 steps (half a beat)</option>
              <option value={3}>3 steps (the classic bounce)</option>
              <option value={4}>4 steps (one beat)</option>
              <option value={6}>6 steps (a beat and a half)</option>
              <option value={8}>8 steps (two beats)</option>
            </select>
          </label>
          <label use:describe={"Echo repeats: low and a sound comes back once or twice; high and it keeps bouncing for a long time."}>
            Echo repeats
            <input
              type="range" min="0" max="0.9" step="0.01"
              value={project.mix.echo_feedback}
              oninput={(e) => setMix({ echo_feedback: e.currentTarget.valueAsNumber })}
            />
          </label>
          <label use:describe={"Room size: how big the space sounds. Small is a tiled bathroom; large is a cathedral, where sounds ring on for seconds."}>
            Room size
            <input
              type="range" min="0" max="1" step="0.01"
              value={project.mix.reverb_size}
              oninput={(e) => setMix({ reverb_size: e.currentTarget.valueAsNumber })}
            />
          </label>
        </div>
        <div class="mixline">
          <label use:describe={"Echo tone: how the repeats age. To the left each repeat gets duller, like an old tape machine; to the right they stay crisp and clear."}>
            Echo tone
            <input
              type="range" min="0" max="1" step="0.01"
              value={project.mix.echo_tone}
              oninput={(e) => setMix({ echo_tone: e.currentTarget.valueAsNumber })}
              ondblclick={() => setMix({ echo_tone: 0.5 })}
            />
          </label>
          <label use:describe={"Triplet echo: the repeats come a little sooner, so three fit where two did. It gives the echo a rolling, galloping bounce."}>
            <input type="checkbox" checked={project.mix.echo_triplet} onchange={(e) => setMix({ echo_triplet: e.currentTarget.checked })} />
            Triplet echo
          </label>
          <label use:describe={"Room tone: the colour of the space. To the left it is dark and soft like a big hall with curtains; to the right bright and shiny like a tiled room or a metal plate."}>
            Room tone
            <input
              type="range" min="0" max="1" step="0.01"
              value={project.mix.reverb_tone}
              oninput={(e) => setMix({ reverb_tone: e.currentTarget.valueAsNumber })}
              ondblclick={() => setMix({ reverb_tone: 0.5 })}
            />
          </label>
          <label use:describe={"Room gap: a tiny wait before the room answers. It keeps the sound itself clear and up front, with its tail arriving just behind it."}>
            Room gap
            <input
              type="range" min="0" max="1" step="0.01"
              value={project.mix.reverb_gap}
              oninput={(e) => setMix({ reverb_gap: e.currentTarget.valueAsNumber })}
            />
          </label>
          <label use:describe={"Pump speed: how fast pumped sounds swell back after each kick. To the left it is slow and heavy; to the right quick and tight."}>
            Pump speed
            <input
              type="range" min="0" max="1" step="0.01"
              value={project.mix.pump_speed}
              oninput={(e) => setMix({ pump_speed: e.currentTarget.valueAsNumber })}
              ondblclick={() => setMix({ pump_speed: 0.5 })}
            />
          </label>
        </div>
      </div>
      <button class="close flat" aria-label="Close" onclick={() => (showMix = false)}><Icon name="close" /></button>
    </aside>
  {/if}

  {#if showAi}
    <aside class="ai">
      <div class="ai-text">
        <strong>Make music with an AI assistant</strong>
        {#if mcp?.url}
          <p>
            This app can be controlled by AI assistants that support MCP (a standard way for AI to
            use apps). Connect one, then ask it for something like "make a chill 90 BPM beat with a
            dreamy melody". Keep this app open while you do.
          </p>
          <p class="label">Address for any MCP-capable assistant:</p>
          <div class="copy">
            <code>{mcp.url}</code>
            <button onclick={() => copy(mcp!.url!)}>Copy</button>
          </div>
          <p class="label">Or, for Claude Code, run this once in a terminal:</p>
          <div class="copy">
            <code>{mcpCommand}</code>
            <button onclick={() => copy(mcpCommand)}>Copy</button>
          </div>
          <p class="fine">Only programs on this computer can connect.</p>
        {:else}
          <p>The AI connection could not start: {mcp?.error ?? "unknown reason"}.</p>
        {/if}
      </div>
      <button class="close flat" aria-label="Close" onclick={() => (showAi = false)}><Icon name="close" /></button>
    </aside>
  {/if}

  <header>
    <button
      class="play tint"
      class:playing
      onclick={togglePlay}
      use:describe={"Play or stop. In the Pattern view it repeats the pattern you are editing; in the Song view it plays the whole song. You can also press the space bar."}
    >
      <Icon name={playing ? "stop" : "play"} size={20} />
      {playing ? "Stop" : "Play"}
    </button>
    <div
      class="master"
      class:hot={meters.peak > -1}
      style:--level={meter(meters.peak)}
      role="meter"
      aria-label="Loudness of the whole mix"
      aria-valuemin={0}
      aria-valuemax={1}
      aria-valuenow={meter(meters.peak)}
      use:describe={"How loud everything is together right now. If it keeps turning red, the mix is pressed against its ceiling and will sound squashed: turn a few rows down."}
    ></div>
    <button
      class="record"
      class:latched={recording}
      disabled={view !== "pattern"}
      aria-pressed={recording}
      onclick={toggleRecording}
      use:describe={`Record: while the pattern goes round, whatever you play is written into it. Play notes with the letter keys (A S D F… are the white keys, W E T Y U the black ones, Z and X move lower or higher), hit the drum rows with the number keys, or use a MIDI keyboard${keyboards.length ? ` (connected: ${keyboards.join(", ")})` : " if you plug one in"}. The keys make sound even when Record is off.`}
    >
      <span class="dot"></span>
      {recording ? "Recording" : "Record"}
    </button>

    <div class="tabs well" role="tablist">
      <button
        role="tab"
        aria-selected={view === "pattern"}
        class:latched={view === "pattern"}
        onclick={() => chooseView("pattern")}
        use:describe={"Pattern view: build one short loop at a time, with drums and notes."}
      >
        Pattern
      </button>
      <button
        role="tab"
        aria-selected={view === "song"}
        class:latched={view === "song"}
        onclick={() => chooseView("song")}
        use:describe={"Song view: line your patterns up in order to turn loops into a full song."}
      >
        Song
      </button>
    </div>

    {#if project}
      <div
        class="bpm"
        use:describe={"Speed, in beats per minute. 90 is laid-back hip-hop, 120 is a dance floor, 170 is drum and bass."}
      >
        <label class="caption" for="bpm">Speed</label>
        <input
          id="bpm"
          type="range" use:fill={project.bpm}
          min="40"
          max="240"
          value={project.bpm}
          oninput={(e) => setBpm(e.currentTarget.valueAsNumber)}
        />
        <input
          class="number"
          type="number"
          min="40"
          max="240"
          aria-label="Beats per minute"
          value={project.bpm}
          onchange={(e) => setBpm(e.currentTarget.valueAsNumber)}
        />
        <span class="caption">BPM</span>
      </div>
      <div
        class="bpm"
        use:describe={"Swing: at zero every step is evenly spaced, like a machine. Turn it up and every second step arrives a little late, which gives the lazy, bouncy feel of hip-hop, lo-fi and house."}
      >
        <label class="caption" for="swing">Swing</label>
        <input
          id="swing"
          class="short"
          type="range" use:fill={project.swing}
          min="0"
          max="1"
          step="0.01"
          value={project.swing}
          oninput={(e) => setSwing(e.currentTarget.valueAsNumber)}
        />
      </div>
      <div
        class="bpm"
        use:describe={"Human: at zero every hit is exactly as loud and exactly on time, like a machine. Turn it up and each hit lands a little differently, the way a person plays. A little is plenty."}
      >
        <label class="caption" for="human">Human</label>
        <input
          id="human"
          class="short"
          type="range" use:fill={project.humanize ?? 0}
          min="0" max="1" step="0.01"
          value={project.humanize ?? 0}
          oninput={(e) => setHumanize(e.currentTarget.valueAsNumber)}
        />
      </div>
    {/if}

    <div class="spacer"></div>

    <div
      class="export"
      use:describe={view === "song"
        ? "Save your whole song as a sound file you can share or use anywhere: MP3, WAV or FLAC."
        : "Save this pattern as a sound file you can share or use anywhere: MP3, WAV or FLAC. Repeats sets how many times it plays."}
    >
      <label
        class="loud"
        use:describe={"Match loudness: turns the file up or down so it is as loud as other music on streaming services, instead of sounding quiet next to it."}
      >
        <input type="checkbox" bind:checked={matchLoudness} /> Match loudness
      </label>
      <button
        class="quiet"
        onclick={exportTracks}
        disabled={exporting}
        use:describe={"Save every row as its own sound file in a folder (drums in one file, bass in another, and so on), for mixing in another app."}
      >
        Tracks…
      </button>
      {#if view === "pattern"}
        <select bind:value={loops} aria-label="Repeats">
          {#each [1, 2, 4, 8, 16] as n}
            <option value={n}>{n}× repeat</option>
          {/each}
        </select>
      {/if}
      <button class="primary tint" onclick={exportSong} disabled={exporting}>
        {exporting ? "Saving…" : view === "song" ? "Export song" : "Export"}
      </button>
    </div>
  </header>

  <nav class="patterns">
    <span class="caption">{view === "song" ? "Paint with" : "Pattern"}</span>
    {#each PATTERN_NAMES as name, i}
      <button
        class="slot"
        class:tint={pattern === i}
        class:latched={pattern === i}
        class:used={used[i]}
        style:--tint={PATTERN_COLORS[i]}
        aria-pressed={pattern === i}
        aria-label={`Pattern ${name}${used[i] ? "" : " (empty)"}`}
        onclick={() => choosePattern(i)}
        use:describe={"A pattern is one short loop: a bar of drums and notes. You get eight, A to H. Make a few different ones (a verse, a chorus, a break) and arrange them in the Song view. Faded letters are still empty."}
      >
        {name}
      </button>
    {/each}

    {#if view === "pattern"}
      <span class="caption gap">Paint as</span>
      <div class="hits well" role="group" aria-label="Hit type">
        {#each HIT_TYPES as type}
          <button
            class:latched={hit === type.kind}
            aria-pressed={hit === type.kind}
            onclick={() => (hit = type.kind)}
            use:describe={`${type.hint} Choose a type here, then click squares in the drum rows to paint it.`}
          >
            {type.label}
          </button>
        {/each}
      </div>
    {/if}

    <div class="spacer"></div>

    {#if view === "pattern" && project}
      {#if bars > 1}
        <div class="hits well" role="group" aria-label="Bar on screen">
          {#each Array(bars) as _, i}
            <button
              class:latched={shownPage === i}
              class:playing={playing && playhead >= 0 && Math.floor(playhead / 16) === i}
              aria-pressed={shownPage === i}
              onclick={() => {
                page = i;
                follow = false;
              }}
              use:describe={"This pattern is longer than one bar, so you edit it one bar at a time. Pick the bar to show. While playing, the view follows the music until you pick one yourself."}
            >
              Bar {i + 1}
            </button>
          {/each}
        </div>
      {/if}
      <select
        aria-label="Pattern length"
        value={bars}
        onchange={(e) => send({ type: "set_pattern_bars", pattern, bars: Number(e.currentTarget.value) }, true)}
        use:describe={"How long this pattern is. One bar repeats quickly; two or four bars give a bass line, melody or chord sequence room to go somewhere. Making it longer copies what you have into the new bars, so nothing goes quiet."}
      >
        <option value={1}>1 bar long</option>
        <option value={2}>2 bars long</option>
        <option value={4}>4 bars long</option>
      </select>
    {/if}

    {#if view === "pattern"}
      <select
        aria-label="Copy this pattern to"
        value=""
        onchange={(e) => {
          const to = Number(e.currentTarget.value);
          e.currentTarget.value = "";
          copyPattern(to);
        }}
        use:describe={"Copy this pattern into another slot, replacing what is there. Handy for making a variation: copy A to B, then change B a little."}
      >
        <option value="" disabled>Copy {PATTERN_NAMES[pattern]} to…</option>
        {#each PATTERN_NAMES as name, i}
          {#if i !== pattern}
            <option value={i}>{name}{used[i] ? " (replaces it)" : ""}</option>
          {/if}
        {/each}
      </select>
      <button
        class="quiet"
        onclick={() => send({ type: "clear_pattern", pattern }, true)}
        use:describe={"Wipe all the squares and notes of this pattern. Your tracks and other patterns stay."}
      >
        Clear {PATTERN_NAMES[pattern]}
      </button>
    {:else}
      <button
        class="quiet"
        onclick={() => send({ type: "clear_song" }, true)}
        use:describe={"Remove every block from the song. Your patterns stay."}
      >
        Clear song
      </button>
    {/if}
  </nav>

  {#if project && view === "song"}
    <SongView bind:project bind:start={songStart} bind:until={songUntil} {pattern} {bar} {send} />
  {:else}
  <section class="grid">
    {#if project}
      {#each project.tracks as track, index (track.id)}
        {@const src = track.source}
        <div
          class="row"
          class:muted={track.muted}
          class:selected={track.id === selected}
          style:--color={src.kind === "drum" ? COLORS[src.sound] : SYNTH_COLOR}
          style:--level={meter(meters.tracks[index])}
        >
          {#if src.kind === "drum"}
            <button
              class="name"
              onclick={() => api.preview(src.sound)}
              use:describe={`${SOUND_HINTS[src.sound]} Click to hear it.`}
            >
              <span class="dot"></span>{track.name}
            </button>
          {:else}
            <button
              class="name"
              onclick={() => {
                selected = track.id;
                api.previewNote(track.id, 57);
              }}
              use:describe={SYNTH_HINT}
            >
              <span class="dot"></span>{track.name}
            </button>
          {/if}
          <button
            class="mute"
            class:tint={track.muted}
            class:latched={track.muted}
            aria-label={track.muted ? `Unmute ${track.name}` : `Mute ${track.name}`}
            aria-pressed={track.muted}
            onclick={() => {
              track.muted = !track.muted;
              send({ type: "set_muted", track: track.id, muted: track.muted });
            }}
            use:describe={"Mute: silence this row without deleting its squares."}
          >
            M
          </button>
          <button
            class="mute"
            class:tint={track.solo}
            class:latched={track.solo}
            aria-label={track.solo ? `Stop soloing ${track.name}` : `Solo ${track.name}`}
            aria-pressed={track.solo}
            onclick={() => {
              track.solo = !track.solo;
              send({ type: "set_solo", track: track.id, solo: track.solo });
            }}
            use:describe={"Solo: hear only this row (and any others you solo), to check what it is doing. Press again to bring the rest back."}
          >
            S
          </button>
          <button
            class="fx"
            class:on={Object.values(track.fx).some((v) => v !== 0) || !!track.effect}
            aria-expanded={fxOpen === track.id}
            aria-label={`Effects for ${track.name}`}
            onclick={() => (fxOpen = fxOpen === track.id ? null : track.id)}
            use:describe={"Effects: change how this sound feels with crunch, echo and space. The button lights up when any of them is on."}
          >
            FX
          </button>
          <input
            class="volume"
            type="range" use:fill={track.volume}
            min="0"
            max="1"
            step="0.01"
            aria-label={`${track.name} volume`}
            value={track.volume}
            oninput={(e) => {
              track.volume = e.currentTarget.valueAsNumber;
              const gesture = api.slideGesture(`volume-${track.id}`);
              send({ type: "set_volume", track: track.id, volume: track.volume }, false, gesture);
            }}
            use:describe={"Volume: how loud this sound is compared to the others."}
          />
          {#if src.kind === "synth"}
            <button
              class="mini"
              aria-label={`Edit the notes of ${track.name}`}
              onclick={() => (selected = track.id)}
              use:describe={"A small picture of this synth's notes. Click to edit them in the piano roll below."}
            >
              {#each src.notes[pattern].filter((n) => n.start < offset + 16 && n.start + n.length > offset) as note (note.id)}
                <span
                  class="bar"
                  style:left={`${((note.start - offset) / 16) * 100}%`}
                  style:width={`${(note.length / 16) * 100}%`}
                  style:top={`${miniNote(src, note.pitch)}%`}
                ></span>
              {/each}
              {#if playhead >= offset && playhead < offset + 16}
                <span class="cursor" style:left={`${((playhead - offset) / 16) * 100}%`}></span>
              {/if}
              {#if src.notes[pattern].length === 0}
                <span class="empty">No notes yet. Click to add some.</span>
              {/if}
            </button>
          {:else}
          <div
            class="steps"
            use:describe={"Each square is a moment in time. Light one up and the sound plays when the line passes it. Drag to paint several."}
          >
            {#each src.steps[pattern].slice(offset, offset + 16) as kind, i}
              {@const step = offset + i}
              <button
                class="step"
                class:on={kind > 0}
                class:loud={kind === 2}
                class:soft={kind === 3}
                class:beat={i % 4 === 0}
                class:now={playhead === step}
                style:grid-column={i + Math.floor(i / 4) + 1}
                aria-label={`${track.name} step ${step + 1}${kind > 0 ? `: ${HIT_TYPES[kind - 1].label}` : ""}`}
                aria-pressed={kind > 0}
                onpointerdown={(e) => {
                  (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
                  // Clicking a square that already has the chosen type clears it.
                  painting = kind === hit ? 0 : hit;
                  stroke = api.newGesture();
                  setStep(track.id, src, step, painting);
                }}
                onpointerenter={() => painting !== null && setStep(track.id, src, step, painting)}
                onkeydown={(e) => {
                  if (e.key !== "Enter") return;
                  stroke = api.newGesture();
                  setStep(track.id, src, step, kind === hit ? 0 : hit);
                }}
              >{kind > 0 ? HIT_TYPES[kind - 1].mark : ""}</button>
            {/each}
          </div>
          {/if}
          <button
            class="remove flat"
            aria-label={`Remove ${track.name}`}
            onclick={() => {
              project!.tracks = project!.tracks.filter((t) => t.id !== track.id);
              send({ type: "remove_track", track: track.id });
            }}
            use:describe={"Remove this row from your beat."}
          >
            <Icon name="close" size={14} />
          </button>
        </div>
        {#if fxOpen === track.id}
          <div class="fxrow" style:--color={src.kind === "drum" ? COLORS[src.sound] : SYNTH_COLOR}>
            <label use:describe={"Crunch: pushes the sound until it breaks up, like a guitar amp turned too loud. Makes it louder, dirtier and more aggressive."}>
              Crunch
              <input
                type="range" use:fill={track.fx.drive} min="0" max="1" step="0.01"
                value={track.fx.drive}
                oninput={(e) => setFx(track, { drive: e.currentTarget.valueAsNumber })}
              />
            </label>
            <label use:describe={"Echo: the sound repeats, quieter each time, bouncing between your left and right speaker in time with the beat. Like shouting into a canyon."}>
              Echo
              <input
                type="range" use:fill={track.fx.echo} min="0" max="1" step="0.01"
                value={track.fx.echo}
                oninput={(e) => setFx(track, { echo: e.currentTarget.valueAsNumber })}
              />
            </label>
            <label use:describe={"Space (reverb): puts the sound in a big room, so it rings on softly after it stops. A little adds depth; a lot sounds like a cathedral."}>
              Space
              <input
                type="range" use:fill={track.fx.reverb} min="0" max="1" step="0.01"
                value={track.fx.reverb}
                oninput={(e) => setFx(track, { reverb: e.currentTarget.valueAsNumber })}
              />
            </label>
            <label use:describe={"Pump: this sound ducks out of the way every time a kick drum hits, then swells back. It makes room for the kick and gives the whole track that breathing, bouncing feel. Great on bass, pads and long sounds."}>
              Pump
              <input
                type="range" use:fill={track.fx.pump} min="0" max="1" step="0.01"
                value={track.fx.pump}
                oninput={(e) => setFx(track, { pump: e.currentTarget.valueAsNumber })}
              />
            </label>
            {#each MORE_FX as knob}
              <label use:describe={knob.hint}>
                {knob.label}
                <input
                  type="range" min={knob.min} max="1" step="0.01"
                  aria-label={`${knob.label} for ${track.name}`}
                  value={track.fx[knob.key]}
                  oninput={(e) => setFx(track, { [knob.key]: e.currentTarget.valueAsNumber })}
                  ondblclick={() => setFx(track, { [knob.key]: 0 })}
                />
              </label>
            {/each}
            {#if effectPlugins.length > 0 || track.effect}
              <label use:describe={"Plugin effect: run this sound through an effect made by another company, installed on your computer. It comes after Crunch and before Pump, Echo and Space, and has its own window with its own controls."}>
                Plugin
                <select
                  aria-label={`Plugin effect for ${track.name}`}
                  value={track.effect?.path ?? ""}
                  onchange={(e) => chooseEffect(track.id, e.currentTarget.value)}
                >
                  <option value="">None</option>
                  {#each effectPlugins as choice}
                    <option value={choice.path}>{choice.name}</option>
                  {/each}
                  {#if track.effect && !effectPlugins.some((c) => c.path === track.effect?.path)}
                    <option value={track.effect.path}>{track.effect.name} (not installed)</option>
                  {/if}
                </select>
              </label>
              {#if track.effect}
                <label use:describe={"Amount: how much of this sound goes through the plugin effect. All the way right is everything; further left blends your untouched sound back in."}>
                  Amount
                  <input
                    type="range" min="0" max="1" step="0.01"
                    aria-label={`Plugin effect amount for ${track.name}`}
                    value={track.effect_amount ?? 1}
                    oninput={(e) => {
                      track.effect_amount = e.currentTarget.valueAsNumber;
                      send({ type: "set_effect_amount", track: track.id, amount: track.effect_amount }, false, api.slideGesture(`amount-${track.id}`));
                    }}
                  />
                </label>
                <button
                  class="quiet"
                  onclick={() => api.openPluginWindow(track.id, true).catch((e) => say(String(e), true))}
                  use:describe={"Open this effect's own window to choose what it does and shape it. What you set there is saved with your song."}
                >
                  Open window
                </button>
              {/if}
            {/if}
            <label use:describe={"Left / right: where this sound sits between your two speakers. Spreading sounds apart makes a mix feel wide; keep the kick and bass in the middle."}>
              L / R
              <input
                type="range" min="-1" max="1" step="0.05"
                aria-label={`Left or right position of ${track.name}`}
                value={track.pan}
                oninput={(e) => {
                  track.pan = e.currentTarget.valueAsNumber;
                  send({ type: "set_pan", track: track.id, pan: track.pan }, false, api.slideGesture(`pan-${track.id}`));
                }}
                ondblclick={() => {
                  track.pan = 0;
                  send({ type: "set_pan", track: track.id, pan: 0 });
                }}
              />
            </label>
            <label use:describe={"Tune: makes this sound higher or lower. On a drum it changes the drum's pitch; on a synth it moves every note. One step is a semitone, 12 is an octave."}>
              Tune
              <input
                type="range" min="-24" max="24" step="1"
                aria-label={`Tuning of ${track.name}`}
                value={track.tune}
                oninput={(e) => {
                  track.tune = e.currentTarget.valueAsNumber;
                  send({ type: "set_tune", track: track.id, semitones: track.tune }, false, api.slideGesture(`tune-${track.id}`));
                }}
              />
              <span class="amount">{track.tune > 0 ? `+${track.tune}` : track.tune}</span>
            </label>
            <Movement {track} setWobble={(wobble) => setWobble(track, wobble)} setSweeps={(sweeps) => setSweeps(track, sweeps)} />
            <div class="trackline">
              <label use:describe={"The name of this row. Give rows names you recognise, like 'Bass' or 'Lead'."}>
                Name
                <input
                  class="rename"
                  type="text"
                  maxlength="40"
                  aria-label={`Name of ${track.name}`}
                  value={track.name}
                  onchange={(e) => {
                    const name = e.currentTarget.value.trim();
                    if (name) send({ type: "rename_track", track: track.id, name }, true);
                    else e.currentTarget.value = track.name;
                  }}
                />
              </label>
              {#if src.kind === "drum"}
                <button
                  class="quiet"
                  onclick={() => surpriseBeat(track)}
                  use:describe={"Surprise me: fills this row with a rhythm that suits its sound. Click again for a different one, or press Undo to get back what you had."}
                >
                  Surprise me
                </button>
              {/if}
              <button
                class="quiet"
                onclick={() => send({ type: "duplicate_track", track: track.id }, true)}
                use:describe={"Make a copy of this row, with the same sound, settings and patterns, right below it."}
              >
                Duplicate
              </button>
              <button
                class="quiet"
                disabled={project!.tracks[0].id === track.id}
                aria-label={`Move ${track.name} up`}
                onclick={() => send({ type: "move_track", track: track.id, to: project!.tracks.findIndex((t) => t.id === track.id) - 1 }, true)}
                use:describe={"Move this row up in the list."}
              >
                ↑
              </button>
              <button
                class="quiet"
                disabled={project!.tracks.at(-1)!.id === track.id}
                aria-label={`Move ${track.name} down`}
                onclick={() => send({ type: "move_track", track: track.id, to: project!.tracks.findIndex((t) => t.id === track.id) + 1 }, true)}
                use:describe={"Move this row down in the list."}
              >
                ↓
              </button>
            </div>
            <button
              class="quiet reset"
              onclick={() => setFx(track, { drive: 0, echo: 0, reverb: 0, pump: 0, crush: 0, low_cut: 0, high_cut: 0, bass: 0, treble: 0, squash: 0, chorus: 0, mid: 0, flanger: 0, phaser: 0, width: 0 })}
              use:describe={"Turn all the built-in effects off for this sound. A plugin effect stays."}
            >
              Reset
            </button>
          </div>
        {/if}
      {/each}

      <div class="add">
        {#if adding}
          {#each soundGroups as group}
            <div class="family">
              <span class="caption">{group}</span>
              {#each sounds.filter((s) => s.group === group) as sound}
                <button
                  class="chip"
                  style:--color={COLORS[sound.id]}
                  onpointerenter={() => api.preview(sound.id)}
                  onclick={() => {
                    adding = false;
                    send({ type: "add_track", sound: sound.id }, true);
                  }}
                  use:describe={SOUND_HINTS[sound.id]}
                >
                  <span class="dot"></span>{sound.label}
                </button>
              {/each}
            </div>
          {/each}
          <div class="family">
            <span class="caption">Instruments</span>
          <button
            class="chip"
            style:--color={SYNTH_COLOR}
            onclick={addSynth}
            use:describe={"Synth: an instrument that plays notes, for melodies and chords. You draw its notes in a piano roll."}
          >
            <span class="dot"></span>Synth (melody)
          </button>
            <button class="quiet" onclick={() => (adding = false)}>Cancel</button>
          </div>
        {:else if project.tracks.length < 16}
          <button
            class="quiet"
            onclick={() => (adding = true)}
            use:describe={"Add another sound to your beat. Hover a sound to hear it first."}
          >
            <Icon name="plus" size={14} /> Add a sound
          </button>
        {/if}
      </div>
    {/if}
  </section>

  {#if project && selectedIndex >= 0}
    <PianoRoll bind:project bind:track={project.tracks[selectedIndex]} {pattern} {offset} {playhead} {plugins} {sampled} problem={(message) => say(message, true)} {send} />
  {/if}
  {/if}

  <footer class:bad={notice?.bad} aria-live="polite">
    <span class="bulb"><Icon name={notice ? (notice.bad ? "warn" : "ok") : "tip"} size={18} /></span>
    {notice?.text ?? hints.text}
  </footer>
</main>

<style>
  /* The shared look (pads, wells, sliders, colours) lives in $lib/theme.css. */

  main {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }

  .spacer {
    flex: 1;
  }

  /* --- File bar --------------------------------------------------------- */

  .filebar {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 6px 14px;
    background: var(--well);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-right: 14px;
    font-size: 16px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .filebar button {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-radius: 7px;
    color: var(--soft);
  }

  .filebar button:hover {
    color: var(--text);
  }

  .filebar button.active {
    --face: var(--pad-hi);
    color: var(--text);
  }

  .divider {
    width: 2px;
    height: 16px;
    margin: 0 8px;
    border-radius: 1px;
    background: var(--line);
  }

  .filename {
    padding-right: 6px;
    color: var(--dim);
  }

  /* --- The New and AI panels ------------------------------------------- */

  .ai {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 16px 20px 18px;
    background: var(--deck);
    border-bottom: 2px solid var(--well);
    user-select: text;
    -webkit-user-select: text;
  }

  .ai-text {
    flex: 1;
    max-width: 760px;
  }

  .ai-text.wide {
    max-width: none;
  }

  .ai strong {
    font-size: 16px;
  }

  .ai p {
    margin: 6px 0;
    color: var(--soft);
    line-height: 1.45;
  }

  .ai .label {
    margin-top: 12px;
    color: var(--dim);
  }

  .ai .fine {
    color: var(--dim);
    font-size: 12px;
  }

  .copy {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .copy code {
    flex: 1;
    padding: 8px 12px;
    border-radius: var(--radius);
    background: var(--well);
    box-shadow: inset 0 2px 0 rgba(0, 0, 0, 0.6);
    font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .copy button {
    margin-bottom: var(--lip);
  }

  .close {
    padding: 7px;
    color: var(--dim);
  }

  .starters {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: 11px 8px;
    margin-top: 12px;
  }

  .starters button {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 10px 12px;
    text-align: left;
    user-select: none;
    -webkit-user-select: none;
  }

  .starters b {
    font-weight: 600;
  }

  .starters span {
    color: var(--dim);
    font-size: 12px;
    line-height: 1.35;
  }

  /* --- Transport: play, view, speed, export ----------------------------- */

  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px 20px;
    padding: 14px 20px 16px;
    background: var(--deck);
    border-bottom: 2px solid var(--well);
  }

  .play {
    --tint: var(--cyan);
    --lip: 4px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-width: 112px;
    padding: 11px 18px 11px 14px;
    border-radius: 11px;
    font-size: 16px;
    font-weight: 700;
  }

  .play.playing {
    --tint: var(--pink);
  }

  .tabs button {
    padding: 7px 16px;
    font-weight: 600;
  }

  .primary {
    --tint: var(--orange);
  }

  .bpm,
  .export {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  /* The speed readout: digits in a well, like a little display. */
  .number {
    width: 54px;
    padding: 6px 4px;
    border: 0;
    border-radius: var(--radius);
    text-align: center;
    font-weight: 700;
    font-size: 17px;
    font-variant-numeric: tabular-nums;
    color: var(--cyan);
    background: var(--well);
    box-shadow:
      inset 0 2px 0 rgba(0, 0, 0, 0.6),
      inset 0 0 0 1px var(--line);
    appearance: textfield;
    -moz-appearance: textfield;
  }

  .number::-webkit-inner-spin-button,
  .number::-webkit-outer-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  .bpm .caption:last-child {
    margin-left: -4px;
  }

  .short {
    width: 80px;
  }

  /* --- Pattern bar ------------------------------------------------------ */

  .patterns {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 7px;
    padding: 12px 20px 14px;
    border-bottom: 2px solid var(--well);
  }

  .patterns > .caption:first-child {
    margin-right: 4px;
  }

  .caption.gap {
    margin-left: 12px;
  }

  .slot {
    flex: none;
    width: 32px;
    padding: 7px 0;
    font-weight: 700;
    color: var(--dim);
  }

  /* A pattern with something in it shows its colour; the chosen one is lit. */
  .slot.used {
    --face: color-mix(in srgb, var(--tint) 20%, var(--pad));
    color: var(--tint);
  }

  .slot.used:hover {
    --face: color-mix(in srgb, var(--tint) 30%, var(--pad));
  }

  .slot.tint,
  .slot.tint:hover {
    --face: var(--tint);
    color: var(--on-color);
  }

  .hits {
    gap: 3px;
  }

  .hits button {
    padding: 5px 8px;
    font-size: 13px;
  }

  .hits button.playing {
    --rim: var(--cyan);
  }

  .patterns select {
    padding: 7px 28px 7px 10px;
    background-position: right 9px center, 0 0;
  }

  .patterns .quiet {
    padding: 7px 12px;
    white-space: nowrap;
  }

  /* --- Track rows ------------------------------------------------------- */

  .grid {
    flex: 1;
    overflow: auto;
    padding: 16px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .row {
    display: grid;
    grid-template-columns: 124px 32px 32px 38px 84px 1fr 26px;
    align-items: center;
    gap: 10px;
    padding-bottom: var(--lip);
  }

  .row.muted .steps,
  .row.muted .mini {
    opacity: 0.35;
  }

  .name,
  .chip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 10px;
    text-align: left;
    font-weight: 600;
    white-space: nowrap;
  }

  .name {
    overflow: hidden;
  }

  .row.selected .name {
    box-shadow:
      inset 0 0 0 2px var(--color),
      0 var(--drop) 0 var(--rim);
  }

  /* The colour of a sound, shown as a tiny pad. */
  .dot {
    flex: none;
    width: 11px;
    height: 11px;
    border-radius: 3px;
    background: var(--color);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.4);
  }

  .mute,
  .fx {
    padding: 8px 0;
    color: var(--dim);
    font-size: 12px;
    font-weight: 700;
  }

  .mute {
    --tint: var(--orange);
  }

  .fx.on {
    --face: color-mix(in srgb, var(--color) 22%, var(--pad));
    color: var(--color);
  }

  .volume {
    --c: var(--color);
    width: 100%;
    min-width: 0;
  }

  .remove {
    padding: 6px;
    color: var(--dim);
  }

  .remove:hover {
    --face: transparent;
    color: var(--pink);
  }

  /* Sixteen pads in four beats, with a little extra room between the beats. */
  .steps {
    display: grid;
    grid-template-columns: repeat(4, 1fr) 3px repeat(4, 1fr) 3px repeat(4, 1fr) 3px repeat(4, 1fr);
    gap: 5px;
  }

  .step {
    --face: var(--cell);
    --shine: rgba(255, 255, 255, 0.05);
    height: 38px;
    padding: 0;
    border-radius: 8px;
    color: var(--on-color);
    font-weight: 700;
    font-size: 15px;
    transition: none;
  }

  .step.beat {
    --face: var(--cell-hi);
  }

  .step:hover {
    --face: var(--pad-hi);
  }

  .step.on {
    --face: var(--color);
    --rim: color-mix(in srgb, var(--color) 45%, #000);
    --shine: rgba(255, 255, 255, 0.45);
  }

  /* Loud hits get a bright ring, soft ones are dimmed, rolls show how many hits. */
  .step.loud {
    box-shadow:
      inset 0 0 0 3px rgba(255, 255, 255, 0.9),
      0 var(--drop) 0 var(--rim);
  }

  .step.soft {
    --face: color-mix(in srgb, var(--color) 40%, var(--cell));
    --rim: color-mix(in srgb, var(--color) 18%, #000);
    --shine: rgba(255, 255, 255, 0.12);
  }

  /* The music presses each pad down as it passes. */
  .step.now {
    --face: var(--pad-hi);
    --drop: 0px;
    transform: translateY(var(--lip));
    box-shadow: inset 0 0 0 2px #ffffff;
  }

  .step.on.now {
    --face: color-mix(in srgb, var(--color) 70%, #ffffff);
  }

  /* A synth row shows a small picture of its notes where drums have pads. */
  .mini {
    --face: var(--cell);
    --shine: rgba(255, 255, 255, 0.05);
    position: relative;
    height: 38px;
    padding: 0;
    overflow: hidden;
    border-radius: 8px;
  }

  .mini:hover {
    --face: var(--cell-hi);
  }

  .row.selected .mini {
    box-shadow:
      inset 0 0 0 2px var(--color),
      0 var(--drop) 0 var(--rim);
  }

  .bar {
    position: absolute;
    height: 5px;
    border-radius: 2px;
    background: var(--color);
  }

  .cursor {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: #ffffff;
  }

  .empty {
    color: var(--dim);
  }

  .fxrow {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 22px;
    margin: -4px 0 4px 134px;
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--well);
    box-shadow:
      inset 0 2px 0 rgba(0, 0, 0, 0.6),
      inset 3px 0 0 var(--color);
  }

  .fxrow label {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--dim);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .fxrow input {
    --c: var(--color);
    width: 90px;
  }

  .fxrow .quiet {
    padding: 5px 12px;
  }

  .export .loud {
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
    color: var(--dim, #9a9db0);
  }

  .fxrow .reset {
    margin-left: auto;
  }

  .fxrow .amount {
    min-width: 2.2em;
    font-variant-numeric: tabular-nums;
    text-transform: none;
  }

  .trackline {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-basis: 100%;
  }

  .fxrow .rename {
    width: 150px;
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid var(--line, #2a2c3a);
    background: transparent;
    color: inherit;
    font: inherit;
    text-transform: none;
    letter-spacing: 0;
    user-select: text;
    -webkit-user-select: text;
  }

  .mixline {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 26px;
    margin-top: 10px;
  }

  .mixline label {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  /* --- Adding a sound --------------------------------------------------- */

  .add {
    display: flex;
    flex-wrap: wrap;
    gap: 11px 8px;
    margin-top: 8px;
  }

  .add > .quiet {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .family {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 9px 6px;
    width: 100%;
  }

  .family .caption {
    width: 134px;
  }

  .chip {
    padding: 7px 12px 7px 10px;
    font-weight: 500;
  }

  /* --- Help line -------------------------------------------------------- */

  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    /* Room for two lines, so long tips don't make the layout jump. */
    min-height: 36px;
    padding: 8px 20px;
    line-height: 18px;
    background: var(--well);
    color: var(--soft);
    user-select: text;
    -webkit-user-select: text;
  }

  .bulb {
    flex: none;
    color: var(--cyan);
  }

  footer.bad {
    color: #ffb3b3;
  }

  footer.bad .bulb {
    color: var(--pink);
  }

  .record {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .record .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #e5484d;
    opacity: 0.55;
  }
  .record.latched .dot {
    opacity: 1;
    animation: record-pulse 1s ease-in-out infinite;
  }
  @keyframes record-pulse {
    50% {
      opacity: 0.35;
    }
  }

  .lists {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: 18px 32px;
  }

  .lists .entry {
    display: flex;
    align-items: baseline;
    gap: 10px;
    width: 100%;
    margin-top: 6px;
    text-align: left;
  }

  .lists .entry span {
    color: var(--dim);
    font-size: 12px;
  }

  .backups {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    max-height: 30vh;
    overflow-y: auto;
  }

  .helphead {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  /* A row's name carries its level meter: a thin line along the bottom that grows with the sound. */
  .row .name {
    background-image: linear-gradient(to right, var(--color) calc(var(--level, 0) * 100%), transparent 0);
    background-size: 100% 3px;
    background-position: left bottom;
    background-repeat: no-repeat;
  }

  .master {
    width: 10px;
    height: 34px;
    border-radius: 4px;
    background: linear-gradient(to top, var(--cyan) calc(var(--level, 0) * 100%), var(--well) 0);
    box-shadow: inset 0 0 0 1px var(--line);
  }

  .master.hot {
    background: linear-gradient(to top, #e5484d calc(var(--level, 0) * 100%), var(--well) 0);
  }
</style>
