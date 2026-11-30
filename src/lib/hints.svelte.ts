/** The plain-language help line at the bottom of the window. */

export const DEFAULT_HINT =
  "Click the squares to place sounds, then press Play to hear your beat.";

export const hints = $state({ text: DEFAULT_HINT });

/** Svelte action: show `text` in the help line while the pointer is over the element. */
export function describe(node: HTMLElement, text: string) {
  const enter = () => (hints.text = text);
  const leave = () => (hints.text = DEFAULT_HINT);
  node.addEventListener("pointerenter", enter);
  node.addEventListener("pointerleave", leave);
  return {
    update(next: string) {
      text = next;
    },
    destroy() {
      node.removeEventListener("pointerenter", enter);
      node.removeEventListener("pointerleave", leave);
    },
  };
}
