<script lang="ts">
  import { untrack } from "svelte";
  import * as api from "$lib/api";
  import { MAX_PITCH, MIN_PITCH, PATTERN_NAMES, STEPS } from "$lib/api";
  import type { Note, PluginChoice, Project, Scale, Send, SynthSource, Track, Wave } from "$lib/api";
  import { describe } from "$lib/hints.svelte";
  import { fill } from "$lib/fill";

  let {
    project = $bindable(),
    track = $bindable(),
    pattern,
    offset,
    playhead,
    plugins,
    sampled,
    problem,
    send,
  }: {
    /** Plugins installed on this computer. */
    plugins: PluginChoice[];
    /** Sampled instruments (real pianos, choirs…) found on this computer. */
    sampled: api.Instrument[];
    /** Shows a message about something that went wrong. */
    problem: (message: string) => void;
    project: Project;
    track: Track;
    pattern: number;
    /** First step of the bar being shown; long patterns are edited one bar at a time. */
    offset: number;
    playhead: number;
    send: Send;
  } = $props();

  /** Installed instrument plugins that could play this track. */
  const instruments = $derived(plugins.filter((p) => p.instrument));

  /** The sampled instrument this track plays, read from what its sampler plugin stored. */
  const playing = $derived.by(() => {
    const plugin = (track.source as SynthSource).plugin;
    if (plugin?.name !== "DecentSampler" || !plugin.state) return null;
    try {
      const name = /_presetName="([^"]*)"/.exec(atob(plugin.state.slice(0, 4000)))?.[1];
      return sampled.find((i) => i.name === name) ?? null;
    } catch {
      return null;
    }
  });
  /** How this track's sampled instrument fades notes in and out, in seconds, read from what the sampler stored. */
  const fades = $derived.by(() => {
    const plugin = (track.source as SynthSource).plugin;
    if (!playing || !plugin?.state) return null;
    try {
      const groups = /<groups\b[^>]*>/.exec(atob(plugin.state))?.[0] ?? "";
      const seconds = (name: string, usual: number) => Number(new RegExp(` ${name}="([^"]*)"`).exec(groups)?.[1] ?? usual);
      return { in: seconds("attack", 0), out: seconds("release", 0.3) };
    } catch {
      return null;
    }
  });
  /** Whether a note is outside what the sampled instrument can play (it would be silent). */
  const silent = (pitch: number) =>
    playing !== null && (pitch + track.tune < playing.low || pitch + track.tune > playing.high);

  async function setFades(change: { in?: number; out?: number }) {
    if (!playing || !fades) return;
    try {
      project = await api.useInstrument(track.id, playing.path, change.in ?? fades.in, change.out ?? fades.out);
    } catch (e) {
      problem(String(e));
    }
  }

  /** Sampled instruments, grouped by the library they came in. */
  const libraries = $derived(
    [...new Set(sampled.map((i) => i.library))].map((library) => ({
      library,
      instruments: sampled.filter((i) => i.library === library),
    })),
  );

  /** Switches the track to a sampled instrument, a plugin (by its path), or the built-in synth (""). */
  async function choosePlayer(value: string) {
    if (!value.startsWith("sampled:")) return choosePlugin(value);
    try {
      project = await api.useInstrument(track.id, value.slice("sampled:".length));
    } catch (e) {
      problem(String(e));
    }
  }

  /** Switches the track to a plugin (by its path), or back to the built-in synth (""). */
  function choosePlugin(path: string) {
    const choice = instruments.find((c) => c.path === path);
    const plugin = choice ? { path: choice.path, name: choice.name, vendor: choice.vendor } : null;
    if (path && !plugin) return; // the "not installed" entry: nothing to switch to
    send({ type: "set_plugin", track: track.id, plugin }, true);
  }

  async function openWindow() {
    try {
      await api.openPluginWindow(track.id);
    } catch (e) {
      problem(String(e));
    }
  }

  /** Number of steps in the whole pattern (16 per bar). */
  const total = $derived(project.pattern_bars[pattern] * STEPS);

  const ROW = 22;
  const NAMES = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];

  const SCALES: { id: Scale; label: string; steps: number[] }[] = [
    { id: "major", label: "Major (happy)", steps: [0, 2, 4, 5, 7, 9, 11] },
    { id: "minor", label: "Minor (moody)", steps: [0, 2, 3, 5, 7, 8, 10] },
    { id: "pentatonic", label: "Pentatonic (always sounds good)", steps: [0, 2, 4, 7, 9] },
    { id: "minor_pentatonic", label: "Minor pentatonic (bluesy)", steps: [0, 3, 5, 7, 10] },
    { id: "phrygian", label: "Phrygian (dark, tense)", steps: [0, 1, 3, 5, 7, 8, 10] },
    { id: "dorian", label: "Dorian (cool, funky)", steps: [0, 2, 3, 5, 7, 9, 10] },
    { id: "harmonic_minor", label: "Harmonic minor (dramatic)", steps: [0, 2, 3, 5, 7, 8, 11] },
    { id: "blues", label: "Blues", steps: [0, 3, 5, 6, 7, 10] },
    { id: "chromatic", label: "All notes (no help)", steps: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
  ];

  const WAVES: { id: Wave; label: string; hint: string }[] = [
    { id: "saw", label: "Buzzy", hint: "Buzzy (saw wave): bright and rich, the classic synth sound for leads and basses." },
    { id: "square", label: "Hollow", hint: "Hollow (square wave): like an old video game or a clarinet." },
    { id: "triangle", label: "Soft", hint: "Soft (triangle wave): gentle and flute-like." },
    { id: "sine", label: "Pure", hint: "Pure (sine wave): the smoothest sound there is, like a whistle. Brightness barely changes it." },
    { id: "pulse", label: "Thin", hint: "" },
    { id: "organ", label: "Organ", hint: "" },
    { id: "epiano", label: "Electric piano", hint: "" },
    { id: "bell", label: "Bell", hint: "" },
    { id: "cowbell", label: "Cowbell", hint: "" },
    { id: "string", label: "Plucked string", hint: "" },
    { id: "noise", label: "Hiss (no pitch)", hint: "" },
  ];

  type Synth = SynthSource["synth"];
  /** A ready-made sound. `crunch` is the distortion it needs to sound right (0 for none). */
  const sound = (label: string, change: Partial<Synth>, crunch = 0) => ({
    label,
    crunch,
    synth: <Synth>{
      wave: "saw", brightness: 0.6, attack: 0, release: 0.3, thickness: 0, pluck: 0, octave: 0,
      glide: 0, resonance: 0, bite: 0, bite_time: 0, sub: 0, noise: 0, mono: false, ...change,
    },
  });

  /** Ready-made sounds: each one just sets the controls for you. */
  const PRESETS = [
    sound("Classic lead", { attack: 0.05 }),
    sound("Fat bass", { brightness: 0.35, release: 0.15, thickness: 0.5, pluck: 0.2, octave: -1 }),
    sound("Sub bass", { wave: "sine", brightness: 1, attack: 0.02, release: 0.15, octave: -1 }),
    sound("808 bass", { wave: "sine", brightness: 1, release: 0.25, pluck: 0.35, octave: -1, glide: 0.4 }, 0.5),
    sound("Growl bass", { brightness: 0.3, release: 0.2, thickness: 1, octave: -1, glide: 0.3 }, 0.4),
    sound("Bass guitar", { wave: "string", brightness: 0.5, release: 0.15, pluck: 0.2, octave: -1 }),
    sound("Acid bass", { brightness: 0.25, release: 0.1, pluck: 0.6, octave: -1, glide: 0.35, resonance: 0.8, bite: 0.7 }, 0.5),
    sound("Rubber bass", { wave: "square", brightness: 0.3, release: 0.12, pluck: 0.4, octave: -1, glide: 0.5, bite: 0.4 }),
    sound("Dreamy pad", { brightness: 0.45, attack: 0.6, release: 0.7, thickness: 0.7 }),
    sound("Pluck", { brightness: 0.4, release: 0.25, thickness: 0.2, pluck: 0.8, bite: 0.5 }),
    sound("Soft keys", { wave: "triangle", brightness: 0.8, release: 0.35, thickness: 0.1, pluck: 0.55 }),
    sound("Electric piano", { wave: "epiano", brightness: 0.7, release: 0.35, pluck: 0.45 }),
    sound("Bells", { wave: "bell", brightness: 0.75, release: 0.4, pluck: 0.75 }),
    sound("Organ", { wave: "organ", brightness: 0.8, attack: 0.02, release: 0.1 }),
    sound("Phonk cowbell", { wave: "cowbell", brightness: 0.75, release: 0.15, pluck: 0.7 }),
    sound("Acoustic guitar", { wave: "string", brightness: 0.8, release: 0.3, pluck: 0.15 }),
    sound("Power chords", { wave: "string", brightness: 0.7, release: 0.15, pluck: 0.3 }, 0.8),
    sound("Harp", { wave: "string", brightness: 0.9, release: 0.5, pluck: 0.1, octave: 1 }),
    sound("Thin lead", { wave: "pulse", brightness: 0.65, release: 0.25, glide: 0.2, bite: 0.3 }),
    sound("Wind sweep", { wave: "noise", brightness: 0.4, attack: 0.7, release: 0.6, resonance: 0.5 }),
    sound("Video game", { wave: "square", brightness: 0.9, release: 0.08, pluck: 0.3, octave: 1 }),
    sound("Huge chords", { brightness: 0.8, attack: 0.02, release: 0.4, thickness: 1, pluck: 0.1 }),
    sound("Flute-ish", { wave: "sine", brightness: 1, attack: 0.25, release: 0.3, thickness: 0.15, octave: 1 }),
    sound("Screamer", { brightness: 0.5, release: 0.2, thickness: 0.3, glide: 0.25, resonance: 0.9, bite: 0.9 }, 0.5),
  ];

  type Drag = {
    mode: "new" | "move" | "resize" | "remove";
    id: number;
    pitch: number;
    start: number;
    length: number;
    /** Column offset between the pointer and the note's start while moving. */
    grab: number;
    changed: boolean;
  };

  let grid: HTMLDivElement | undefined = $state();
  let scroller: HTMLDivElement | undefined = $state();
  let drag = $state<Drag | null>(null);
  let lastLength = 2;
  /** Whether the second row of sound controls is showing. */
  let more = $state(false);
  let lane: HTMLDivElement | undefined = $state();
  let loudStroke = 0;
  let scrolledFor = "";

  // The parent only renders this component for synth tracks.
  const src = $derived(track.source as SynthSource);
  /** The notes of the pattern being edited. */
  const notes = $derived(src.notes[pattern]);

  const inScale = (pitch: number) => {
    const steps = SCALES.find((s) => s.id === project.scale)!.steps;
    return steps.includes((pitch - project.root + 120) % 12);
  };

  /** The scale's notes from low to high, for stepping up and down in key. */
  const ladder = $derived.by(() => {
    const list: number[] = [];
    for (let p = MIN_PITCH; p <= MAX_PITCH; p++) if (inScale(p)) list.push(p);
    return list;
  });

  /** With Chords on, a click places a whole chord: the note, and the ones two and four scale steps above it. */
  let chords = $state(false);
  function chordOn(pitch: number): number[] {
    const at = ladder.indexOf(pitch);
    if (at < 0) return [pitch];
    return [at, at + 2, at + 4].filter((i) => i < ladder.length).map((i) => ladder[i]);
  }

  /**
   * Writes a fresh melody into this pattern: a few rhythm shapes, and a tune
   * that wanders up and down the scale by small steps and comes home to the
   * key's own note. It replaces what was there; Undo brings that back.
   */
  function surprise() {
    const lowest = Math.max(48, playing ? playing.low - track.tune : 0);
    const highest = Math.min(74, playing ? playing.high - track.tune : 127);
    const pool = ladder.filter((p) => p >= lowest && p <= highest);
    if (pool.length < 3) return problem("There are too few notes to make a tune from here.");
    const homes = pool.map((p, i) => (p % 12 === project.root ? i : -1)).filter((i) => i >= 0);
    const home = homes[Math.floor(homes.length / 2)] ?? Math.floor(pool.length / 2);
    const SHAPES = [
      [[0, 2], [2, 2], [4, 4], [8, 2], [10, 2], [12, 4]],
      [[0, 4], [4, 2], [6, 2], [8, 4], [12, 2], [14, 2]],
      [[0, 3], [3, 3], [6, 2], [8, 3], [11, 3], [14, 2]],
      [[0, 2], [3, 1], [4, 2], [8, 2], [11, 1], [12, 4]],
      [[0, 6], [6, 2], [8, 6], [14, 2]],
    ];
    const pick = <T,>(list: T[]) => list[Math.floor(Math.random() * list.length)];
    const barCount = total / STEPS;
    // The same rhythm in most bars makes it sound like one tune rather than noise.
    const main = pick(SHAPES);
    const made: { pitch: number; start: number; length: number; velocity: number }[] = [];
    let at = home;
    for (let bar = 0; bar < barCount; bar++) {
      const shape = bar % 2 === 1 && Math.random() < 0.5 ? pick(SHAPES) : main;
      shape.forEach(([start, length], i) => {
        const first = bar === 0 && i === 0;
        const last = bar === barCount - 1 && i === shape.length - 1;
        if (first || last) at = home;
        else at = Math.max(0, Math.min(pool.length - 1, at + pick([-2, -1, -1, 0, 1, 1, 2])));
        made.push({
          pitch: pool[at],
          start: bar * STEPS + start,
          length,
          velocity: start % 8 === 0 ? 0.9 : 0.6 + Math.round(Math.random() * 20) / 100,
        });
      });
    }
    send({ type: "set_notes", track: track.id, pattern, notes: made }, true);
  }

  /**
   * Pitches shown, top to bottom: the notes of the chosen scale, plus any
   * other pitch that already holds a note so nothing is ever hidden.
   */
  const rows = $derived.by(() => {
    const used = new Set(notes.map((n) => n.pitch));
    const list: number[] = [];
    for (let p = MAX_PITCH; p >= MIN_PITCH; p--) {
      if (inScale(p) || used.has(p)) list.push(p);
    }
    return list;
  });

  /** Notes as drawn: the one being dragged shows its in-progress position. */
  const shown = $derived.by(() => {
    const d = drag;
    let list: Note[] = notes;
    if (d && d.mode !== "new") list = list.filter((n) => n.id !== d.id);
    if (d && d.mode !== "remove") {
      const velocity = notes.find((n) => n.id === d.id)?.velocity ?? 0.8;
      list = [...list, { id: d.id, pitch: d.pitch, start: d.start, length: d.length, velocity }];
    }
    return list;
  });

  /** Loudness shown per step: the loudest note starting there, or null if none does. */
  const loudness = $derived(
    Array.from({ length: STEPS }, (_, col) => {
      const here = notes.filter((n) => n.start === col + offset);
      return here.length ? Math.max(...here.map((n) => n.velocity)) : null;
    }),
  );

  /** Dragging in the loudness lane sets how hard the notes starting at that step are played. */
  function onLoudness(e: PointerEvent) {
    if (!lane) return;
    if (e.type === "pointerdown") {
      lane.setPointerCapture(e.pointerId);
      loudStroke = api.newGesture();
    } else if (!lane.hasPointerCapture(e.pointerId)) {
      return;
    }
    const rect = lane.getBoundingClientRect();
    const col = Math.min(STEPS - 1, Math.max(0, Math.floor(((e.clientX - rect.left) / rect.width) * STEPS)));
    const raw = 1 - (e.clientY - rect.top) / rect.height;
    const velocity = Math.round(Math.min(1, Math.max(0.05, raw)) * 100) / 100;
    for (const note of notes) {
      if (note.start !== col + offset || note.velocity === velocity) continue;
      note.velocity = velocity;
      send({ type: "set_velocity", track: track.id, pattern, note: note.id, velocity }, false, loudStroke);
    }
  }

  const label = (pitch: number) => `${NAMES[pitch % 12]}${Math.floor(pitch / 12) - 1}`;

  // When a different track is opened, scroll its notes (or the middle) into view.
  $effect(() => {
    const id = `${track.id}/${pattern}/${offset}`;
    if (!scroller || id === scrolledFor) return;
    scrolledFor = id;
    // Untracked, so editing notes does not make the view jump. The panel may
    // not have its final size yet, so wait until it does before measuring it.
    const centre = (tries: number) =>
      requestAnimationFrame(() =>
        untrack(() => {
          if (!scroller) return;
          if (scroller.clientHeight < 40 && tries > 0) return void centre(tries - 1);
          const here = notes.filter((n) => n.start >= offset && n.start < offset + STEPS);
          const pitches = (here.length ? here : notes).map((n) => n.pitch);
          const middle = pitches.length ? pitches.reduce((a, b) => a + b, 0) / pitches.length : 60;
          const index = rows.findIndex((p) => p <= middle);
          scroller.scrollTop = Math.max(0, (index + 0.5) * ROW - scroller.clientHeight / 2);
        }),
      );
    centre(20);
  });

  function cellAt(e: PointerEvent | MouseEvent) {
    const rect = grid!.getBoundingClientRect();
    const colWidth = rect.width / STEPS;
    // `col` is counted from the start of the pattern, not of the bar on screen.
    const col = offset + Math.min(STEPS - 1, Math.max(0, Math.floor((e.clientX - rect.left) / colWidth)));
    const row = Math.min(rows.length - 1, Math.max(0, Math.floor((e.clientY - rect.top) / ROW)));
    const note = notes.find(
      (n) => n.pitch === rows[row] && col >= n.start && col < n.start + n.length,
    );
    // The last few pixels of a note are its resize handle.
    const rightEdge = note ? rect.left + (note.start + note.length - offset) * colWidth : 0;
    const onHandle = !!note && rightEdge - e.clientX <= 8;
    return { col, pitch: rows[row], note, onHandle };
  }

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0 || drag) return;
    const { col, pitch, note, onHandle } = cellAt(e);
    grid!.setPointerCapture(e.pointerId);
    if (note) {
      drag = {
        mode: onHandle ? "resize" : "move",
        id: note.id,
        pitch: note.pitch,
        start: note.start,
        length: note.length,
        grab: col - note.start,
        changed: false,
      };
    } else {
      const length = Math.min(lastLength, total - col);
      drag = { mode: "new", id: -1, pitch, start: col, length, grab: 0, changed: false };
    }
    api.previewNote(track.id, pitch);
  }

  function onPointerMove(e: PointerEvent) {
    const d = drag;
    if (!d || d.mode === "remove" || !grid?.hasPointerCapture(e.pointerId)) return;
    const { col, pitch } = cellAt(e);
    const before = `${d.pitch}/${d.start}/${d.length}`;
    if (d.mode === "move") {
      d.start = Math.min(total - d.length, Math.max(0, col - d.grab));
      if (pitch !== d.pitch) {
        d.pitch = pitch;
        api.previewNote(track.id, pitch);
      }
    } else {
      d.length = Math.max(1, col - d.start + 1);
    }
    if (before !== `${d.pitch}/${d.start}/${d.length}`) d.changed = true;
  }

  async function onPointerUp(e: PointerEvent) {
    const d = drag;
    if (!d || d.mode === "remove" || !grid?.hasPointerCapture(e.pointerId)) return;
    grid.releasePointerCapture(e.pointerId);
    const { pitch, start, length } = d;
    // The drag stays on screen until the engine answers, so nothing flickers.
    if (d.mode === "new") {
      lastLength = length;
      const stroke = api.newGesture();
      for (const each of chords ? chordOn(pitch) : [pitch]) {
        await send({ type: "add_note", track: track.id, pattern, pitch: each, start, length }, true, stroke);
      }
    } else if (d.changed) {
      lastLength = length;
      await send(
        { type: "move_note", track: track.id, pattern, note: d.id, pitch, start, length },
        true,
      );
    } else if (d.mode === "move") {
      // A plain click on a note removes it, like clicking a lit square.
      d.mode = "remove";
      await send({ type: "remove_note", track: track.id, pattern, note: d.id }, true);
    }
    drag = null;
  }

  function onPointerCancel() {
    if (drag && drag.mode !== "remove") drag = null;
  }

  function setSynth(change: Partial<SynthSource["synth"]>) {
    Object.assign(src.synth, change);
    const gesture = api.slideGesture(`synth-${track.id}`);
    send({ type: "set_synth", track: track.id, synth: { ...src.synth } }, false, gesture);
  }

  function setScale(root: number, scale: Scale) {
    project.root = root;
    project.scale = scale;
    send({ type: "set_scale", root, scale });
  }
</script>

<section class="panel">
  <div class="controls">
    <strong class="title">{track.name} · pattern {PATTERN_NAMES[pattern]}</strong>

    {#if instruments.length > 0 || src.plugin}
      <label use:describe={"Played by: the instrument that turns these notes into sound. The built-in synth is always there. Real instruments are recordings of actual pianos, voices, strings and so on, played by the free Decent Sampler plugin; to add more, put Decent Sampler instruments in the 'Stepple Instruments' folder in your home folder and restart. Plugins are extra instruments installed on your computer, made by other companies; each has its own window with its own controls."}>
        Played by
        <select
          aria-label="Instrument"
          value={playing ? `sampled:${playing.path}` : (src.plugin?.path ?? "")}
          onchange={(e) => choosePlayer(e.currentTarget.value)}
        >
          <option value="">Built-in synth</option>
          {#each libraries as group}
            <optgroup label={`Real instruments · ${group.library}`}>
              {#each group.instruments as instrument}
                <option value={`sampled:${instrument.path}`}>{instrument.name}</option>
              {/each}
            </optgroup>
          {/each}
          {#each instruments as choice}
            <option value={choice.path}>{choice.name}</option>
          {/each}
          {#if src.plugin && !instruments.some((c) => c.path === src.plugin?.path)}
            <option value={src.plugin.path}>{src.plugin.name} (not installed)</option>
          {/if}
        </select>
      </label>
    {/if}

    {#if src.plugin}
      <button
        class="more on"
        onclick={openWindow}
        use:describe={"Open this plugin's own window to pick and shape its sound. What you set there is saved with your song. Volume and the FX row still work on top of it."}
      >
        Open {src.plugin.name} window
      </button>
      {#if playing && fades}
        <label use:describe={"Fade in: how long each note takes to reach full loudness. All the way left it starts at once, for stabs and rhythms; further right it swells in slowly, for pads. Many instruments come set to a slow swell."}>
          Fade in
          <input
            type="range" use:fill={Math.sqrt(Math.min(fades.in, 4) / 4)} min="0" max="1" step="0.01"
            aria-label="Fade in"
            value={Math.sqrt(Math.min(fades.in, 4) / 4)}
            onchange={(e) => setFades({ in: Math.round(e.currentTarget.valueAsNumber ** 2 * 4000) / 1000 })}
          />
        </label>
        <label use:describe={"Fade out: how long each note rings on after it ends. Short makes tight, separate notes; long lets them melt into each other."}>
          Fade out
          <input
            type="range" use:fill={Math.sqrt(Math.min(fades.out, 4) / 4)} min="0.05" max="1" step="0.01"
            aria-label="Fade out"
            value={Math.sqrt(Math.min(fades.out, 4) / 4)}
            onchange={(e) => setFades({ out: Math.round(e.currentTarget.valueAsNumber ** 2 * 4000) / 1000 })}
          />
        </label>
        <span class="plugin-note">{playing.name} plays the notes that are not greyed out.</span>
      {:else}
        <span class="plugin-note">This track's sound comes from {src.plugin.name}.</span>
      {/if}
    {:else}

    <select
      aria-label="Ready-made sounds"
      value=""
      onchange={(e) => {
        const preset = PRESETS[Number(e.currentTarget.value)];
        e.currentTarget.value = "";
        setSynth({ ...preset.synth });
        // A ready-made sound also sets Crunch (some need it, the rest switch it off),
        // as part of the same undo step. Echo, Space and Pump are left as they were.
        if (track.fx.drive !== preset.crunch) {
          track.fx.drive = preset.crunch;
          send({ type: "set_fx", track: track.id, fx: { ...track.fx } }, false, api.slideGesture(`synth-${track.id}`));
        }
        api.previewNote(track.id, 57);
      }}
      use:describe={"Ready-made sounds: pick one and all the controls jump to a good starting point, including Crunch in the FX row. You can still tweak everything afterwards."}
    >
      <option value="" disabled>Sounds…</option>
      {#each PRESETS as preset, i}
        <option value={i}>{preset.label}</option>
      {/each}
    </select>

    <label use:describe={"Shape: the raw sound the instrument starts from, before the knobs shape it. Buzzy and Hollow are classic synth sounds, Soft and Pure are gentle, and the rest imitate real instruments. Hiss has no pitch at all."}>
      Shape
      <select
        value={src.synth.wave}
        aria-label="Sound shape"
        onchange={(e) => {
          setSynth({ wave: e.currentTarget.value as Wave });
          api.previewNote(track.id, 57);
        }}
      >
        {#each WAVES as wave}
          <option value={wave.id}>{wave.label}</option>
        {/each}
      </select>
    </label>

    <label use:describe={"Brightness: turn it down for a dull, muffled sound (like hearing music through a wall), up for a sharp, sparkly one."}>
      Brightness
      <input
        type="range" use:fill={src.synth.brightness} min="0" max="1" step="0.01"
        value={src.synth.brightness}
        oninput={(e) => setSynth({ brightness: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Fade in: at zero each note hits instantly, like a piano key. Higher and it swells in slowly, like a violin."}>
      Fade in
      <input
        type="range" use:fill={src.synth.attack} min="0" max="1" step="0.01"
        value={src.synth.attack}
        oninput={(e) => setSynth({ attack: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Fade out: how long a note keeps ringing after it ends. Low is short and tight, high is long and dreamy."}>
      Fade out
      <input
        type="range" use:fill={src.synth.release} min="0" max="1" step="0.01"
        value={src.synth.release}
        oninput={(e) => setSynth({ release: e.currentTarget.valueAsNumber })}
      />
    </label>

    <button
      class="more quiet"
      class:on={more}
      aria-expanded={more}
      onclick={() => (more = !more)}
      use:describe={"More knobs for shaping the sound: thickness, pluck, octave, slide, squelch, bite, sub and air."}
    >
      {more ? "Fewer knobs" : "More knobs"}
    </button>

    {#if more}
    <label use:describe={"Thickness: layers slightly out-of-tune copies of the sound on top of each other, like a choir instead of one singer. Higher is wider and fatter."}>
      Thickness
      <input
        type="range" use:fill={src.synth.thickness} min="0" max="1" step="0.01"
        value={src.synth.thickness}
        oninput={(e) => setSynth({ thickness: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Pluck: at zero a note stays loud for as long as it lasts, like an organ. Higher and it dies away quickly after the start, like a plucked string."}>
      Pluck
      <input
        type="range" use:fill={src.synth.pluck} min="0" max="1" step="0.01"
        value={src.synth.pluck}
        oninput={(e) => setSynth({ pluck: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Octave: moves the whole instrument lower or higher without changing the tune. Go down for bass, up for sparkly melodies."}>
      Octave
      <select
        value={src.synth.octave}
        aria-label="Octave"
        onchange={(e) => {
          setSynth({ octave: Number(e.currentTarget.value) });
          api.previewNote(track.id, 57);
        }}
      >
        {#each [2, 1, 0, -1, -2] as octave}
          <option value={octave}>{octave > 0 ? `+${octave}` : octave}</option>
        {/each}
      </select>
    </label>

    <label use:describe={"Slide: at zero, notes jump from one to the next. Turn it up and the pitch bends smoothly between them, like a finger sliding along a string. The synth then plays one note at a time; make two notes overlap to tie them together."}>
      Slide
      <input
        type="range" use:fill={src.synth.glide} min="0" max="1" step="0.01"
        value={src.synth.glide}
        oninput={(e) => setSynth({ glide: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Squelch: makes the sound whistle and ring right where Brightness cuts it off. Low is smooth; high is wet, rubbery and nasal. Try it with Brightness turned down."}>
      Squelch
      <input
        type="range" use:fill={src.synth.resonance} min="0" max="1" step="0.01"
        value={src.synth.resonance}
        oninput={(e) => setSynth({ resonance: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Bite: every note starts bright and quickly turns dull, like saying 'wow'. Louder notes bite harder, and Pluck makes it snap shut faster. Bite plus Squelch plus Slide is the famous acid sound."}>
      Bite
      <input
        type="range" use:fill={src.synth.bite} min="0" max="1" step="0.01"
        value={src.synth.bite}
        oninput={(e) => setSynth({ bite: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Bite time: how long the 'wow' of Bite takes. All the way left it follows Pluck; further right it closes slower, for long sweeping notes."}>
      Bite time
      <input
        type="range" use:fill={src.synth.bite_time ?? 0} min="0" max="1" step="0.01"
        value={src.synth.bite_time ?? 0}
        oninput={(e) => setSynth({ bite_time: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Sub: adds a pure, deep tone one octave below every note. It gives basses weight you feel more than hear, and stays full even when the sound is muffled."}>
      Sub
      <input
        type="range" use:fill={src.synth.sub ?? 0} min="0" max="1" step="0.01"
        value={src.synth.sub ?? 0}
        oninput={(e) => setSynth({ sub: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"Air: mixes hiss into every note. A little makes pads breathe and flutes sound blown; a lot makes basses gritty."}>
      Air
      <input
        type="range" use:fill={src.synth.noise ?? 0} min="0" max="1" step="0.01"
        value={src.synth.noise ?? 0}
        oninput={(e) => setSynth({ noise: e.currentTarget.valueAsNumber })}
      />
    </label>
    <label use:describe={"One at a time: only one note sounds at once, and each new note cuts off the last. Bass lines and lead melodies get tighter this way. (Slide does the same, but bends between the notes.)"}>
      <input type="checkbox" checked={src.synth.mono ?? false} onchange={(e) => setSynth({ mono: e.currentTarget.checked })} />
      One at a time
    </label>
    {/if}
    {/if}

    <div class="spacer"></div>

    <label use:describe={"Key and scale: the set of notes that sound good together. Only those notes are shown, so you cannot hit a wrong one. It applies to the whole song."}>
      Key
      <select
        value={project.root}
        aria-label="Key"
        onchange={(e) => setScale(Number(e.currentTarget.value), project.scale)}
      >
        {#each NAMES as name, i}
          <option value={i}>{name}</option>
        {/each}
      </select>
      <select
        value={project.scale}
        aria-label="Scale"
        onchange={(e) => setScale(project.root, e.currentTarget.value as Scale)}
      >
        {#each SCALES as scale}
          <option value={scale.id}>{scale.label}</option>
        {/each}
      </select>
      <button
        class="more quiet"
        class:on={chords}
        aria-pressed={chords}
        onclick={() => (chords = !chords)}
        use:describe={"Chords: when this is on, one click places three notes at once that sound good together (a chord), built on the note you clicked. Chords are what give music its mood."}
      >
        Chords
      </button>
      <button
        class="more quiet"
        onclick={surprise}
        use:describe={"Surprise me: writes a new little tune into this pattern, using only notes that fit your key. Don't like it? Click again, or press Undo to get back what you had."}
      >
        Surprise me
      </button>
    </label>
  </div>

  <div class="scroller" bind:this={scroller}>
    <div class="keys">
      {#each rows as pitch (pitch)}
        <button
          class="key"
          class:root={pitch % 12 === project.root}
          class:off={!inScale(pitch)}
          class:silent={silent(pitch)}
          onpointerdown={() => api.previewNote(track.id, pitch)}
          use:describe={`${label(pitch)}: click to hear this note. Higher rows are higher notes.`}
        >
          {label(pitch)}
        </button>
      {/each}
    </div>

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="grid"
      bind:this={grid}
      style:height={`${rows.length * ROW}px`}
      onpointerdown={onPointerDown}
      onpointermove={onPointerMove}
      onpointerup={onPointerUp}
      onpointercancel={onPointerCancel}
      use:describe={"Click an empty spot to add a note, and drag while holding to make it longer. Drag a note to move it, drag its right edge to stretch it, click it to remove it."}
    >
      {#each rows as pitch (pitch)}
        <div class="lane" class:root={pitch % 12 === project.root} class:off={!inScale(pitch)} class:silent={silent(pitch)}></div>
      {/each}
      <div class="lines"></div>
      {#if playhead >= offset && playhead < offset + STEPS}
        <div class="playhead" style:left={`${((playhead - offset) / STEPS) * 100}%`}></div>
      {/if}
      {#each shown as note (note.id)}
        {@const row = rows.indexOf(note.pitch)}
        {#if row >= 0}
          <div
            class="note"
            class:dragging={drag?.id === note.id}
            style:opacity={0.4 + 0.6 * note.velocity}
            style:top={`${row * ROW + 1}px`}
            style:left={`${((note.start - offset) / STEPS) * 100}%`}
            style:width={`${(note.length / STEPS) * 100}%`}
          >
            <span class="handle"></span>
          </div>
        {/if}
      {/each}
    </div>
  </div>

  <div class="loud">
    <div class="loud-label">Loudness</div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="loud-lane"
      bind:this={lane}
      onpointerdown={onLoudness}
      onpointermove={onLoudness}
      use:describe={"Loudness: how hard each note is played. Drag a bar up or down. Mixing loud and soft notes is what makes a bass line or melody feel alive instead of robotic."}
    >
      {#each loudness as level, col}
        {#if level !== null}
          <div class="loud-bar" style:left={`${(col / STEPS) * 100}%`} style:height={`${level * 100}%`}></div>
        {/if}
      {/each}
    </div>
  </div>
</section>

<style>
  .panel {
    --color: #3bc9db;
    display: flex;
    flex-direction: column;
    /* Up to 390px, but never more than about half the window, so the drum rows keep their room. */
    height: clamp(250px, 46vh, 390px);
    flex: none;
    background: var(--deck);
    border-top: 2px solid var(--well);
  }

  .controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 18px;
    padding: 10px 20px 12px;
    border-bottom: 2px solid var(--well);
  }

  .title {
    color: var(--color);
    font-weight: 600;
  }

  .spacer {
    flex: 1;
  }

  label {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--dim);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  input[type="range"] {
    --c: var(--color);
    width: 70px;
  }

  select {
    padding-top: 6px;
    padding-bottom: 6px;
    font-size: 14px;
    font-weight: 400;
    letter-spacing: 0;
    text-transform: none;
    color: var(--text);
  }

  .more {
    padding: 6px 12px;
  }

  .plugin-note {
    color: #9a9db0;
  }

  .more.on {
    color: var(--text);
    box-shadow: inset 0 0 0 2px var(--pad-hi);
  }

  .loud {
    display: flex;
    flex: none;
    height: 44px;
    padding-right: 20px;
    border-top: 2px solid var(--well);
    background: var(--ink);
  }

  .loud-label {
    flex: none;
    width: 64px;
    padding-right: 10px;
    box-sizing: border-box;
    color: var(--dim);
    font-size: 11px;
    line-height: 44px;
    text-align: right;
  }

  .loud-lane {
    position: relative;
    flex: 1;
    cursor: ns-resize;
    touch-action: none;
    background: linear-gradient(to right, var(--line) 1px, transparent 1px) 0 0 / 25% 100%;
  }

  .loud-bar {
    position: absolute;
    bottom: 0;
    width: calc(6.25% - 3px);
    margin-left: 1px;
    border-radius: 3px 3px 0 0;
    background: var(--color);
    pointer-events: none;
  }

  .scroller {
    flex: 1;
    display: flex;
    overflow-y: auto;
    padding: 0 20px 0 0;
  }

  .keys {
    flex: none;
    width: 64px;
    position: sticky;
    left: 0;
  }

  .key {
    display: block;
    width: 100%;
    height: 22px;
    padding: 0 10px 0 0;
    border-radius: 0;
    border-bottom: 1px solid var(--ink);
    box-shadow: none;
    transform: none;
    color: var(--dim);
    font-size: 11px;
    text-align: right;
  }

  .key:active {
    --face: var(--cyan);
    color: var(--on-color);
  }

  .key.root {
    --face: var(--pad-hi);
    color: var(--text);
    font-weight: 700;
  }

  .key.off {
    font-style: italic;
    opacity: 0.6;
  }

  .grid {
    position: relative;
    /* Notes from other bars of a long pattern sit outside the view. */
    overflow: hidden;
    flex: 1;
    cursor: crosshair;
    touch-action: none;
  }

  .lane {
    height: 22px;
    box-sizing: border-box;
    border-bottom: 1px solid var(--ink);
    background: var(--cell);
  }

  .lane.root {
    background: var(--cell-hi);
  }

  .lane.off {
    background: repeating-linear-gradient(45deg, var(--cell) 0 6px, var(--deck) 6px 12px);
  }

  /* Vertical lines: a faint one per step, a stronger one per beat. */
  .lines {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background:
      linear-gradient(to right, #4f4d63 2px, transparent 2px) 0 0 / 25% 100%,
      linear-gradient(to right, var(--ink) 1px, transparent 1px) 0 0 / 6.25% 100%;
  }

  .playhead {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 6.25%;
    background: rgba(255, 255, 255, 0.09);
    border-left: 2px solid #ffffff;
    box-sizing: border-box;
    pointer-events: none;
  }

  .note {
    position: absolute;
    height: 19px;
    box-sizing: border-box;
    border-radius: 5px;
    background: var(--color);
    /* A small pad: light along the top, a darker edge along the bottom. */
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.45),
      inset 0 -3px 0 rgba(0, 0, 0, 0.28),
      0 0 0 1px rgba(0, 0, 0, 0.4);
    pointer-events: none;
  }

  .note.dragging {
    filter: brightness(1.3);
  }

  .handle {
    position: absolute;
    top: 4px;
    bottom: 6px;
    right: 3px;
    width: 3px;
    border-radius: 2px;
    background: rgba(0, 0, 0, 0.35);
  }

  /* Notes the sampled instrument cannot play: nothing would sound there. */
  .lane.silent {
    background-image: repeating-linear-gradient(135deg, transparent 0 6px, rgba(128, 128, 128, 0.18) 6px 12px);
  }

  .key.silent {
    opacity: 0.35;
  }
</style>
