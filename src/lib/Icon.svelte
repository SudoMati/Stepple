<script lang="ts">
  /** Stepple's own small icons: thick rounded lines and solid pads, drawn on a 24 by 24 grid. */
  export type IconName =
    | "undo"
    | "redo"
    | "assistant"
    | "play"
    | "stop"
    | "close"
    | "plus"
    | "tip"
    | "ok"
    | "warn";

  let { name, size = 16 }: { name: IconName; size?: number } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2.6"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if name === "undo"}
    <path d="M9.5 4.5 4 10l5.5 5.5" />
    <path d="M4.5 10H15a4 4 0 0 1 4 4v1.5a4 4 0 0 1-4 4h-3.5" />
  {:else if name === "redo"}
    <path d="M14.5 4.5 20 10l-5.5 5.5" />
    <path d="M19.5 10H9a4 4 0 0 0-4 4v1.5a4 4 0 0 0 4 4h3.5" />
  {:else if name === "assistant"}
    <!-- A speech bubble with a row of pads in it: ask for a beat. -->
    <path d="M5.5 3.5h13a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H12l-4.5 4v-4h-2a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3Z" stroke-width="2.2" />
    <g fill="currentColor" stroke="none">
      <rect x="6.2" y="8.3" width="3.4" height="3.4" rx="0.9" opacity="0.5" />
      <rect x="10.3" y="8.3" width="3.4" height="3.4" rx="0.9" />
      <rect x="14.4" y="8.3" width="3.4" height="3.4" rx="0.9" opacity="0.5" />
    </g>
  {:else if name === "play"}
    <path d="M8 6v12l10.5-6L8 6Z" fill="currentColor" />
  {:else if name === "stop"}
    <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" fill="currentColor" />
  {:else if name === "close"}
    <path d="m6.5 6.5 11 11m0-11-11 11" />
  {:else if name === "plus"}
    <path d="M12 5.5v13M5.5 12h13" />
  {:else if name === "tip"}
    <rect x="3.5" y="3.5" width="17" height="17" rx="5" stroke-width="2.2" />
    <path d="M12 11.5v4.5" />
    <circle cx="12" cy="7.9" r="1.5" fill="currentColor" stroke="none" />
  {:else if name === "ok"}
    <path d="m5 12.5 4.5 4.5L19 7.5" />
  {:else if name === "warn"}
    <path d="M12 4 21 19.5H3L12 4Z" stroke-width="2.2" />
    <path d="M12 10v4" />
    <circle cx="12" cy="16.6" r="0.6" fill="currentColor" />
  {/if}
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
