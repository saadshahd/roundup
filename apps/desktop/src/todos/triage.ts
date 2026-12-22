import { captureFocus } from "../keys/focus";
import { modalOpen } from "../keys/registry";
import { surfaceOpen } from "../ui/openSurfaces";
import { createSignal } from "solid-js";

const [on, setOn] = createSignal(false, { ownedWrite: true });

const [commentFor, setCommentFor] = createSignal<number | null>(null);

let commentFocus = captureFocus();

const plain = (event: KeyboardEvent, nesting: boolean) => !event.repeat && !event.isComposing && !event.metaKey && !event.ctrlKey && !event.altKey && (!event.shiftKey || nesting && event.code === "Tab");

export const triage = {
  on, set: setOn, commentFor,
  canKey: (event: KeyboardEvent, section: HTMLElement | undefined, todosTab: boolean, nesting = false) => section?.isConnected === true && !section.closest("[hidden], [inert]") && todosTab
    && event.target instanceof Element && (event.target === document.body || event.target.closest(".shelf, .shelf-tabs") !== null)
    && plain(event, nesting)
    && !event.target.closest("input, textarea, select, [contenteditable]")
    && !modalOpen() && !surfaceOpen(),
  askComment: (id: number | null) => { if (id !== null) commentFocus = captureFocus(true); setCommentFor(id); },
  focusComment: (move: () => void) => commentFocus(move),
};

export { idOfRow, rowButtonOf } from "./listModel";
