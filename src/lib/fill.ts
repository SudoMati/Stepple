/**
 * Svelte action for sliders: keeps the `--v` CSS variable (0 to 1) in step with
 * the slider's value, so the theme can draw how full the slot is.
 */
export function fill(node: HTMLInputElement, value: number) {
  const paint = (v: number) => {
    const min = Number(node.min) || 0;
    const max = node.max === "" ? 100 : Number(node.max);
    const share = max > min ? (v - min) / (max - min) : 0;
    node.style.setProperty("--v", String(Math.min(1, Math.max(0, share))));
  };
  // Dragging moves the handle before the app's own state catches up.
  const onInput = () => paint(node.valueAsNumber);
  node.addEventListener("input", onInput);
  paint(value);
  return {
    update: paint,
    destroy: () => node.removeEventListener("input", onInput),
  };
}
