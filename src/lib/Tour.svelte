<script lang="ts">
  import { onMount } from "svelte";

  let {
    playing,
    done,
  }: {
    /** Whether music is playing, so the first step can move on by itself. */
    playing: boolean;
    done: () => void;
  } = $props();

  /** Each stop: what to point at (a CSS selector), and what to say about it. */
  const STOPS = [
    {
      at: "header .play",
      title: "Press Play",
      text: "There is already a small beat here. Press Play (or the space bar) to hear it go round and round. Press it again to stop.",
    },
    {
      at: "main section.grid",
      title: "Each row is a sound, each square a moment",
      text: "Time runs from left to right. A lit square means that sound plays at that moment. Click squares to switch them on and off, and listen to the beat change. You cannot break anything.",
    },
    {
      at: "main .add",
      title: "Add more sounds",
      text: "Want a clap, a cowbell or another instrument? Add a row here. Every row has its own volume, and an FX button with effects such as echo.",
    },
    {
      at: "section.panel",
      title: "Notes and melodies",
      text: "This is the piano roll for the row that plays notes. Higher up means a higher note. Click to add a note, drag it to move it, drag its end to make it longer. Only notes that sound good together are shown, so it is hard to play a wrong one.",
    },
    {
      at: "nav.patterns",
      title: "Patterns: your building blocks",
      text: "What you just made is pattern A. Pick B to make a different loop, for example a busier one for the chorus. You get eight.",
    },
    {
      at: "header .tabs",
      title: "Turn loops into a song",
      text: "In the Song view you line your patterns up in the order they should play: an intro, a build-up, a big moment, an ending.",
    },
    {
      at: "header .record",
      title: "Play it yourself",
      text: "Your computer keyboard is a piano: the keys A S D F G H J are the white keys. The number keys hit the drums. Switch Record on and what you play is written into the pattern. A MIDI keyboard works too, just plug it in.",
    },
    {
      at: "header .export",
      title: "Share what you made",
      text: "Happy with it? Save it as an MP3 or WAV file that plays anywhere. That is the whole idea. Hover over anything to read what it does, and have fun!",
    },
  ];

  let index = $state(0);
  let box = $state<{ x: number; y: number; w: number; h: number } | null>(null);
  const stop = $derived(STOPS[index]);

  /** Finds the thing the current stop is about and remembers where it is. */
  function locate() {
    const target = document.querySelector(stop.at);
    if (!target) {
      box = null;
      return;
    }
    const r = target.getBoundingClientRect();
    box = { x: r.left - 6, y: r.top - 6, w: r.width + 12, h: r.height + 12 };
  }

  $effect(() => {
    void index;
    document.querySelector(stop.at)?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    locate();
  });

  // Pressing Play is the first step's whole point, so move on once it happens.
  let heard = false;
  $effect(() => {
    if (index === 0 && playing && !heard) {
      heard = true;
      setTimeout(() => {
        if (index === 0) index = 1;
      }, 2500);
    }
  });

  onMount(() => {
    // The screen can scroll or change size under the highlight.
    const timer = setInterval(locate, 300);
    return () => clearInterval(timer);
  });

  function next() {
    if (index + 1 < STOPS.length) index += 1;
    else done();
  }
</script>

<svelte:window onresize={locate} />

{#if box}
  <div class="ring" style:left="{box.x}px" style:top="{box.y}px" style:width="{box.w}px" style:height="{box.h}px"></div>
{/if}
<div class="card" role="dialog" aria-label="Guided tour">
  <div class="count">Step {index + 1} of {STOPS.length}</div>
  <strong>{stop.title}</strong>
  <p>{stop.text}</p>
  <div class="buttons">
    <button class="flat" onclick={done}>Skip the tour</button>
    <span class="spacer"></span>
    {#if index > 0}
      <button class="quiet" onclick={() => (index -= 1)}>Back</button>
    {/if}
    <button class="tint" style:--tint="var(--cyan)" onclick={next}>
      {index + 1 < STOPS.length ? "Next" : "Start making music"}
    </button>
  </div>
</div>

<style>
  .ring {
    position: fixed;
    z-index: 90;
    border-radius: 14px;
    pointer-events: none;
    box-shadow:
      0 0 0 3px var(--cyan),
      0 0 0 9999px rgba(0, 0, 0, 0.45);
    transition:
      left 0.25s,
      top 0.25s,
      width 0.25s,
      height 0.25s;
  }

  .card {
    position: fixed;
    z-index: 91;
    right: 24px;
    bottom: 24px;
    width: min(400px, calc(100vw - 48px));
    padding: 16px 18px;
    border-radius: 14px;
    background: var(--deck);
    box-shadow:
      0 0 0 2px var(--line),
      0 12px 40px rgba(0, 0, 0, 0.5);
    user-select: text;
    -webkit-user-select: text;
  }

  .count {
    color: var(--dim);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  strong {
    display: block;
    margin-top: 4px;
    font-size: 17px;
  }

  p {
    margin: 8px 0 14px;
    color: var(--soft);
    line-height: 1.5;
  }

  .buttons {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .spacer {
    flex: 1;
  }
</style>
