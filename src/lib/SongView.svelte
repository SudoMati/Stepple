<script lang="ts">
  import { PATTERN_COLORS, PATTERN_NAMES, SONG_BARS, newGesture } from "$lib/api";
  import type { Project, Send, Track } from "$lib/api";
  import { describe } from "$lib/hints.svelte";

  let {
    project = $bindable(),
    start = $bindable(),
    until = $bindable(),
    pattern,
    bar,
    send,
  }: {
    project: Project;
    /** The bar Play starts from, or null for the beginning. */
    start: number | null;
    /** If set, Play keeps repeating from `start` up to (not including) this bar. */
    until: number | null;
    pattern: number;
    bar: number;
    send: Send;
  } = $props();

  /** A click picks where Play starts (again to clear); a shift-click marks the end of a stretch to repeat. */
  function mark(at: number, extend: boolean) {
    if (extend) {
      const from = start ?? 0;
      start = Math.min(from, at);
      until = Math.max(from, at) + 1;
    } else if (start === at && until === null) {
      start = null;
    } else {
      start = at;
      until = null;
    }
  }

  const CELL = 32;
  const bars = Array.from({ length: SONG_BARS }, (_, i) => i);

  let scroller: HTMLElement | undefined = $state();
  /** What a drag is painting: a pattern, `null` to erase, or `undefined` when not dragging. */
  let painting: number | null | undefined = undefined;
  /** One paint stroke is one undo step. */
  let stroke = 0;

  /** The bar after the last block: where the song ends and starts over. */
  const end = $derived(
    Math.max(0, ...project.tracks.map((t) => t.song.findLastIndex((c) => c !== null) + 1)),
  );

  function setCell(track: Track, at: number, value: number | null) {
    if (track.song[at] === value) return;
    track.song[at] = value;
    send({ type: "set_cell", track: track.id, bar: at, pattern: value }, false, stroke);
  }

  /** Fills a whole bar with the chosen pattern, or empties it if it is already full of it. */
  function setBar(at: number) {
    const full = project.tracks.every((t) => t.song[at] === pattern);
    const value = full ? null : pattern;
    for (const t of project.tracks) t.song[at] = value;
    send({ type: "set_bar", bar: at, pattern: value });
  }

  // Keep the playing bar in view.
  $effect(() => {
    if (bar < 0 || !scroller) return;
    const left = bar * CELL;
    const visible = scroller.clientWidth - 140;
    if (left < scroller.scrollLeft || left + CELL > scroller.scrollLeft + visible) {
      scroller.scrollLeft = left;
    }
  });
</script>

<svelte:window onpointerup={() => (painting = undefined)} />

<section class="song" bind:this={scroller}>
  <div class="sheet" style:--size={`${CELL}px`}>
    <div class="line marks">
      <div class="label">Play from</div>
      {#each bars as at}
        <button
          class="mark"
          class:group={at % 4 === 0}
          class:from={start === at}
          class:within={start !== null && until !== null && at >= start && at < until}
          aria-label={`Start playing at bar ${at + 1}`}
          aria-pressed={start === at}
          onclick={(e) => mark(at, e.shiftKey)}
          use:describe={"Click to make Play start from this bar instead of the beginning (click again to clear). Hold Shift and click a later bar to keep repeating the stretch in between, which is handy for working on one part."}
        >
          {start === at ? "▶" : ""}
        </button>
      {/each}
    </div>

    <div class="line head">
      <div class="label">Bar</div>
      {#each bars as at}
        <button
          class="number"
          class:group={at % 4 === 0}
          class:now={at === bar}
          class:past={at >= end}
          aria-label={`Fill bar ${at + 1} with pattern ${PATTERN_NAMES[pattern]}`}
          onclick={() => setBar(at)}
          use:describe={"A bar is one play-through of a pattern. Click a bar number to fill that whole column with the chosen pattern, or click again to empty it."}
        >
          {at + 1}
        </button>
      {/each}
    </div>

    {#each project.tracks as track (track.id)}
      <div class="line">
        <button
          class="label flat"
          class:muted={track.muted}
          aria-pressed={track.muted}
          onclick={() => {
            track.muted = !track.muted;
            send({ type: "set_muted", track: track.id, muted: track.muted });
          }}
          use:describe={track.muted ? `${track.name} is muted. Click to hear it again.` : `Click to mute ${track.name} for the whole song.`}
        >
          {track.name}
        </button>
        {#each track.song as cell, at}
          <button
            class="cell"
            class:group={at % 4 === 0}
            class:on={cell !== null}
            class:now={at === bar}
            style:--color={cell !== null ? PATTERN_COLORS[cell] : null}
            aria-label={`${track.name}, bar ${at + 1}: ${cell === null ? "empty" : `pattern ${PATTERN_NAMES[cell]}`}`}
            onpointerdown={(e) => {
              (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
              painting = cell === pattern ? null : pattern;
              stroke = newGesture();
              setCell(track, at, painting);
            }}
            onpointerenter={() => painting !== undefined && setCell(track, at, painting)}
            onkeydown={(e) => {
              if (e.key !== "Enter") return;
              stroke = newGesture();
              setCell(track, at, cell === pattern ? null : pattern);
            }}
            use:describe={"Paint a block to make this row play the chosen pattern during this bar. Click a block with the same letter to erase it. Drag to paint many."}
          >
            {cell !== null ? PATTERN_NAMES[cell] : ""}
          </button>
        {/each}
      </div>
    {/each}

    {#if project.tracks.length === 0}
      <p class="empty">Add some sounds in the Pattern view first.</p>
    {:else if end === 0}
      <p class="empty">The song is empty. Pick a pattern above and paint some blocks.</p>
    {/if}
  </div>
</section>

<style>
  .song {
    flex: 1;
    overflow: auto;
    padding: 0 0 20px;
  }

  .sheet {
    width: max-content;
    padding-right: 20px;
  }

  .line {
    display: flex;
    align-items: center;
    height: calc(var(--size) + 4px);
  }

  .line.head {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--ink);
    height: 34px;
  }

  .label {
    position: sticky;
    left: 0;
    z-index: 1;
    flex: none;
    width: 120px;
    padding: 0 10px 0 20px;
    line-height: calc(var(--size) + 4px);
    height: calc(var(--size) + 4px);
    border-radius: 0;
    text-align: left;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    background: var(--ink);
    box-sizing: border-box;
  }

  .head .label {
    color: var(--dim);
    font-weight: 400;
    line-height: 34px;
  }

  .label.muted {
    opacity: 0.4;
  }

  button {
    flex: none;
    box-sizing: border-box;
    width: calc(var(--size) - 3px);
    margin-right: 3px;
    padding: 0;
    border-radius: 6px;
    --lip: 2px;
  }

  /* Extra room before every fourth bar, so phrases of four are easy to see. */
  button.group {
    margin-left: 6px;
  }

  .line.marks {
    height: 18px;
  }

  .marks .label {
    color: var(--dim, #9a9db0);
    font-weight: 400;
    font-size: 11px;
    line-height: 18px;
  }

  .mark {
    height: 14px;
    background: transparent;
    color: #10131a;
    font-size: 9px;
    line-height: 14px;
    border-radius: 4px;
  }

  .mark:hover {
    background: #3d4054;
  }

  .mark.within {
    background: color-mix(in srgb, #69db7c 35%, transparent);
  }

  .mark.from {
    background: #69db7c;
  }

  .number {
    height: 24px;
    --face: transparent;
    box-shadow: none;
    transform: none;
    color: var(--dim);
    font-size: 12px;
  }

  .number:hover {
    --face: var(--pad);
  }

  .number.past {
    opacity: 0.45;
  }

  .number.now {
    --face: var(--text);
    color: var(--on-color);
    font-weight: 700;
    opacity: 1;
  }

  .cell {
    height: calc(var(--size) - 2px);
    --face: var(--cell);
    --shine: rgba(255, 255, 255, 0.05);
    color: var(--on-color);
    font-weight: 700;
    transition: none;
  }

  .cell:hover {
    --face: var(--pad-hi);
  }

  .cell.on {
    --face: var(--color);
    --rim: color-mix(in srgb, var(--color) 45%, #000);
    --shine: rgba(255, 255, 255, 0.45);
  }

  /* The bar being played is pressed down, like the pads in the Pattern view. */
  .cell.now {
    --drop: 0px;
    transform: translateY(var(--lip));
    box-shadow: inset 0 0 0 2px #ffffff;
  }

  .empty {
    position: sticky;
    left: 0;
    width: max-content;
    margin: 16px 20px;
    color: var(--dim);
  }
</style>
