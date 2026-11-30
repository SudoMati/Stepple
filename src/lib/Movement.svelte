<script lang="ts">
  import type { Sweep, SweepTarget, Track, Wobble } from "$lib/api";
  import { describe } from "$lib/hints.svelte";
  import Icon from "$lib/Icon.svelte";
  import { fill } from "$lib/fill";

  let {
    track,
    setWobble,
    setSweeps,
  }: {
    track: Track;
    setWobble: (wobble: Wobble) => void;
    setSweeps: (sweeps: Sweep[]) => void;
  } = $props();

  const STILL: Wobble = { target: "off", steps: 4, depth: 0.5, shape: "smooth" };
  const MAX_SWEEPS = 8;
  const wobble = $derived(track.wobble ?? STILL);
  const sweeps = $derived(track.sweeps ?? []);

  const SPEEDS = [
    { steps: 1, label: "Very fast" },
    { steps: 2, label: "Twice a beat" },
    { steps: 4, label: "Every beat" },
    { steps: 8, label: "Every 2 beats" },
    { steps: 16, label: "Every bar" },
    { steps: 32, label: "Every 2 bars" },
    { steps: 64, label: "Every 4 bars" },
  ];

  /** What a sweep can move, with the lowest value it takes (the highest is always 1). */
  const TARGETS: { id: SweepTarget; label: string; min: number }[] = [
    { id: "volume", label: "Volume", min: 0 },
    { id: "high_cut", label: "High cut", min: 0 },
    { id: "low_cut", label: "Low cut", min: 0 },
    { id: "reverb", label: "Space", min: 0 },
    { id: "echo", label: "Echo", min: 0 },
    { id: "drive", label: "Crunch", min: 0 },
    { id: "crush", label: "Lo-fi", min: 0 },
    { id: "chorus", label: "Chorus", min: 0 },
    { id: "pan", label: "L / R", min: -1 },
    { id: "bass", label: "Bass", min: -1 },
    { id: "treble", label: "Treble", min: -1 },
    { id: "mid", label: "Middle", min: -1 },
    { id: "phaser", label: "Phaser", min: 0 },
    { id: "flanger", label: "Flanger", min: 0 },
    { id: "width", label: "Width", min: 0 },
  ];
  const lowest = (what: SweepTarget) => TARGETS.find((t) => t.id === what)?.min ?? 0;

  /** The song's bars the track plays in, so a new sweep lands somewhere sensible. */
  const lastBar = $derived(Math.max(1, track.song.findLastIndex((cell) => cell !== null) + 1));

  function changeSweep(index: number, change: Partial<Sweep>) {
    const next = sweeps.map((sweep, i) => {
      if (i !== index) return sweep;
      const merged = { ...sweep, ...change };
      // Keep at least one bar between the two ends, and both values in range.
      merged.from_bar = Math.max(0, Math.min(63, Math.round(merged.from_bar)));
      merged.until_bar = Math.max(merged.from_bar + 1, Math.min(64, Math.round(merged.until_bar)));
      const min = lowest(merged.what);
      merged.from = Math.max(min, Math.min(1, merged.from));
      merged.to = Math.max(min, Math.min(1, merged.to));
      return merged;
    });
    setSweeps(next);
  }

  function addSweep() {
    // A fade-in over the first bars the track plays is the most common thing to want.
    setSweeps([...sweeps, { what: "volume", from_bar: 0, until_bar: Math.min(4, lastBar), from: 0, to: 1 }]);
  }
</script>

<div class="movement">
  <div class="line">
    <label
      use:describe={"Wobble: keeps one thing about this sound moving back and forth in time with the music, over and over. On volume it pulses or chops, on left / right it sways between your speakers, on brightness it goes 'wow-wow' (the famous wobble bass)."}
    >
      Wobble
      <select
        aria-label={`What wobbles on ${track.name}`}
        value={wobble.target}
        onchange={(e) => setWobble({ ...wobble, target: e.currentTarget.value as Wobble["target"] })}
      >
        <option value="off">Off</option>
        <option value="volume">Volume</option>
        <option value="pan">Left / right</option>
        <option value="filter">Brightness</option>
      </select>
    </label>
    {#if wobble.target !== "off"}
      <label use:describe={"How long one back-and-forth takes. It always stays in time with the beat."}>
        Speed
        <select
          aria-label={`Wobble speed for ${track.name}`}
          value={wobble.steps}
          onchange={(e) => setWobble({ ...wobble, steps: Number(e.currentTarget.value) })}
        >
          {#each SPEEDS as speed}
            <option value={speed.steps}>{speed.label}</option>
          {/each}
          {#if !SPEEDS.some((s) => s.steps === wobble.steps)}
            <option value={wobble.steps}>Every {wobble.steps} steps</option>
          {/if}
        </select>
      </label>
      <label use:describe={"How far it moves. A little is a gentle shimmer; all the way is dramatic."}>
        Amount
        <input
          type="range" use:fill={wobble.depth} min="0" max="1" step="0.01"
          aria-label={`Wobble amount for ${track.name}`}
          value={wobble.depth}
          oninput={(e) => setWobble({ ...wobble, depth: e.currentTarget.valueAsNumber })}
        />
      </label>
      <label
        use:describe={"The way it moves. Smooth glides there and back. Ramp starts normal, drifts away, then snaps back. Chop is all or nothing: half the time normal, half the time fully changed."}
      >
        Shape
        <select
          aria-label={`Wobble shape for ${track.name}`}
          value={wobble.shape}
          onchange={(e) => setWobble({ ...wobble, shape: e.currentTarget.value as Wobble["shape"] })}
        >
          <option value="smooth">Smooth</option>
          <option value="ramp">Ramp</option>
          <option value="chop">Chop</option>
        </select>
      </label>
    {/if}
    <button
      class="quiet"
      disabled={sweeps.length >= MAX_SWEEPS}
      onclick={addSweep}
      use:describe={"Sweep: slowly slide a setting during part of your song. Fade this sound in at the start, fade it out at the end, or open up its brightness in the bars before the big moment. Sweeps happen when the Song plays, not while one pattern repeats."}
    >
      + Sweep
    </button>
  </div>
  {#each sweeps as sweep, index}
    {@const min = lowest(sweep.what)}
    <div class="line sweep">
      <span class="word">Slide</span>
      <select
        aria-label="What this sweep changes"
        value={sweep.what}
        onchange={(e) => changeSweep(index, { what: e.currentTarget.value as SweepTarget })}
      >
        {#each TARGETS as target}
          <option value={target.id}>{target.label}</option>
        {/each}
      </select>
      <span class="word">from</span>
      <input
        type="range" use:fill={sweep.from} {min} max="1" step="0.01"
        aria-label="Value at the start of the sweep"
        value={sweep.from}
        oninput={(e) => changeSweep(index, { from: e.currentTarget.valueAsNumber })}
        use:describe={"Where the setting starts. All the way left is none (or silent, for Volume)."}
      />
      <span class="word">to</span>
      <input
        type="range" use:fill={sweep.to} {min} max="1" step="0.01"
        aria-label="Value at the end of the sweep"
        value={sweep.to}
        oninput={(e) => changeSweep(index, { to: e.currentTarget.valueAsNumber })}
        use:describe={"Where the setting ends up."}
      />
      <span class="word">over bars</span>
      <input
        class="bar"
        type="number" min="1" max="64"
        aria-label="First bar of the sweep"
        value={sweep.from_bar + 1}
        onchange={(e) => changeSweep(index, { from_bar: (e.currentTarget.valueAsNumber || 1) - 1 })}
      />
      <span class="word">to</span>
      <input
        class="bar"
        type="number" min="1" max="64"
        aria-label="Last bar of the sweep"
        value={sweep.until_bar}
        onchange={(e) => changeSweep(index, { until_bar: e.currentTarget.valueAsNumber || sweep.from_bar + 1 })}
      />
      <button
        class="flat"
        aria-label="Remove this sweep"
        onclick={() => setSweeps(sweeps.filter((_, i) => i !== index))}
        use:describe={"Remove this sweep."}
      >
        <Icon name="close" size={12} />
      </button>
    </div>
  {/each}
</div>

<style>
  .movement {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex-basis: 100%;
  }

  .line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 22px;
  }

  .sweep {
    gap: 8px 10px;
  }

  .word {
    color: var(--dim);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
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
    width: 90px;
  }

  .quiet {
    padding: 5px 12px;
  }

  .bar {
    width: 52px;
    padding: 5px 8px;
    border: 0;
    border-radius: var(--radius);
    background: var(--well);
    box-shadow: inset 0 0 0 1px var(--line);
    font-variant-numeric: tabular-nums;
  }
</style>
