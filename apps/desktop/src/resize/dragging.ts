import { createSignal } from "solid-js";

const [resizeDragging, setResizeDragging] = createSignal(false);

export { resizeDragging, setResizeDragging };
