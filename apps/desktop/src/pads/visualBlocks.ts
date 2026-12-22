import { Plugin, TextSelection } from "@milkdown/kit/prose/state";
import type { EditorState } from "@milkdown/kit/prose/state";
import type { Node as DocumentNode } from "@milkdown/kit/prose/model";
import { Decoration, DecorationSet } from "@milkdown/kit/prose/view";
import type { EditorView } from "@milkdown/kit/prose/view";
import { copy } from "./copy";
import { mountFullScreen } from "./fullScreen";

export type VisualContext = {
  text: string;
  readonly: boolean;
  /** Replaces this block's text, as the user's own edit of the document. */
  replace(text: string): void;
  place?(): BlockPlace;
};

export type BlockPlace = { n: number; heading: string | null };

/** Fills `host` with the rendering and returns what releases it. */
export type VisualMount = (host: HTMLElement, context: VisualContext) => () => void;

export type VisualKind = {
  mount: VisualMount;
  /** Mermaid shows its text while the cursor is in it; a Drawing is edited only on its canvas. */
  textWhenFocused: boolean;
  /** VF1: the block carries the Full screen control. */
  fullScreen?: boolean;
};

type Block = { node: DocumentNode; pos: number; kind: VisualKind };

/** U148: a block that cannot be drawn shows its text and one error line in place of the drawing. */
export const element = <Tag extends keyof HTMLElementTagNameMap>(tag: Tag, className?: string, text?: string) => {
  const node = document.createElement(tag);

  if (className) node.className = className;

  if (text !== undefined) node.textContent = text;

  return node;
};

export const showUnreadable = (host: HTMLElement, text: string, message: string) => {
  const source = document.createElement("pre");
  const line = document.createElement("p");

  source.textContent = text;
  line.className = "visual-error";
  line.setAttribute("role", "alert");
  line.textContent = message;
  host.replaceChildren(source, line);

  return () => {};
};

/** The error line of a renderer that threw or failed to load: its message's first line. */
export const notDrawn = (failure: Error) => copy.notDrawn(failure.message.split("\n")[0] ?? "");

/** Mounts a block, or shows its text and the failure when its renderer throws. */
const mountOrShow = (mount: VisualMount, host: HTMLElement, context: VisualContext) => {
  try {
    return mount(host, context);
  } catch (thrown) {
    if (!(thrown instanceof Error)) throw thrown;

    return showUnreadable(host, context.text, notDrawn(thrown));
  }
};

/** Replaces the paragraph holding the cursor with an empty fenced block; the Pad's `/` menu runs it. */
export const insertBlock = (view: EditorView, { language, body }: { language: string; body: string }) => {
  const { $from } = view.state.selection;
  const codeBlock = view.state.schema.nodes.code_block;

  if (!codeBlock) return;
  const block = codeBlock.create({ language }, view.state.schema.text(body));

  view.dispatch(view.state.tr.replaceWith($from.before(), $from.after(), block));
};

const blocksOf = (doc: DocumentNode, kinds: ReadonlyMap<string, VisualKind>) => {
  const blocks: Block[] = [];

  doc.descendants((node, pos) => {
    if (node.type.name !== "code_block") return;
    const kind = kinds.get(String(node.attrs.language ?? "").trim().toLowerCase());

    if (kind) blocks.push({ node, pos, kind });
  });

  return blocks;
};

const placeOf = (doc: DocumentNode, blocks: Block[], index: number): BlockPlace => {
  const at = blocks[index]?.pos ?? 0;
  const isPick = (block: Block) => String(block.node.attrs.language ?? "").trim().toLowerCase() === "pick";
  let heading: string | null = null;

  doc.descendants((node, pos) => {
    if (pos >= at) return false;

    if (node.type.name === "heading") heading = node.textContent;

    return true;
  });

  return { n: blocks.slice(0, index + 1).filter(isPick).length, heading };
};

const focusedIn = (state: EditorState, { node, pos }: Block) =>
  state.selection.from > pos && state.selection.to < pos + node.nodeSize;

/**
 * VF3: a wheel over `host` reaches what it holds only while focus is inside it, or while `free` holds; otherwise nothing inside hears it, so the page beneath scrolls. A press inside focuses `host`; Escape that nothing inside cancelled, a press outside or Tab away give the wheel back. Escape travels on, so a handler the page delegates still hears it.
 */
const wheelOnFocus = (host: HTMLElement, free: () => boolean) => {
  const focused = () => host.matches(":focus-within");

  host.tabIndex = -1;
  // listener-owner: the host belongs to this widget, which the Pad drops with it.
  host.addEventListener(
    "wheel",
    (event) => {
      if (!focused() && !free()) event.stopPropagation();
    },
    { capture: true, passive: true },
  );
  // Capture: a pan-zoom library cancels its own press, which keeps the browser from moving focus here.
  // listener-owner: as above.
  host.addEventListener(
    "pointerdown",
    () => {
      if (!focused()) host.focus({ preventScroll: true });
    },
    true,
  );
  // listener-owner: as above.
  host.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || event.defaultPrevented || free() || !focused() || !(document.activeElement instanceof HTMLElement)) return;
    document.activeElement.blur();
  });
};

/**
 * U148, U149: a fenced block of a visual kind (`mermaid`, `excalidraw`) renders beside its own text. The document keeps the code block, so the stored Markdown is the block's text byte for byte; only an edit changes it.
 */
export const visualBlocks = (kinds: ReadonlyMap<string, VisualKind>, readonly: () => boolean) => {
  // What each block's widget was built from, and the text it last wrote itself: a write of its own keeps the widget, any other change builds a new one.
  const slots = new Map<number, { loaded: string; own: string }>();
  // The editor's own first focus puts the cursor in a leading block; only the user's key or pointer opens a block's text.
  let armed = false;

  const arm = () => {
    armed = true;

    return false;
  };

  return new Plugin({
    props: {
      handleDOMEvents: { keydown: arm, mousedown: arm },
      decorations(state) {
        const decorations: Decoration[] = [];
        const locked = readonly();

        blocksOf(state.doc, kinds).forEach((block, index) => {
          const text = block.node.textContent;
          const slot = slots.get(index) ?? { loaded: text, own: text };

          if (text !== slot.own) {
            slot.loaded = text;
            slot.own = text;
          }

          slots.set(index, slot);
          const open = block.kind.textWhenFocused && !locked && armed && focusedIn(state, block);

          decorations.push(Decoration.node(block.pos, block.pos + block.node.nodeSize, { class: open ? "visual-source is-open" : "visual-source" }));

          if (open) return;

          let release: (() => void) | undefined;

          decorations.push(
            Decoration.widget(
              block.pos + block.node.nodeSize,
              (view) => {
                const host = document.createElement("div");

                host.className = "visual-block";
                host.contentEditable = "false";

                let stage = host;
                let leaveFull: (() => void) | undefined;

                if (block.kind.fullScreen) {
                  const control = document.createElement("div");

                  stage = document.createElement("div");
                  control.className = "visual-full-control";
                  stage.className = "visual-block-body";
                  host.append(control, stage);
                  leaveFull = mountFullScreen(control, stage, host);
                }

                // VF1 puts the full-screen layer inside the host; the block there always takes the wheel, and its Escape is the layer's.
                // VF3: Mermaid has no camera to pan or zoom, so the wheel over it always scrolls the Pad and it never takes focus.
                if (!block.kind.textWhenFocused) wheelOnFocus(host, () => stage.classList.contains("is-full"));

                const unmount = mountOrShow(block.kind.mount, stage, {
                  text: slot.loaded,
                  readonly: locked,
                  replace: (next) => {
                    const target = blocksOf(view.state.doc, kinds)[index];

                    if (!target || target.node.textContent === next) return;
                    slot.own = next;
                    replaceText(view, target, next);
                  },
                  place: () => placeOf(view.state.doc, blocksOf(view.state.doc, kinds), index),
                });

                release = () => {
                  unmount();
                  leaveFull?.();
                };

                if (!locked && block.kind.textWhenFocused)
                  // listener-owner: the host belongs to this widget, which the Pad drops with it.
                  host.addEventListener("click", (event) => {
                    if (event.target instanceof Element && event.target.closest(".visual-full-control button, .visual-full, .app-dialog-backdrop")) return;
                    armed = true;
                    const target = blocksOf(view.state.doc, kinds)[index];

                    if (!target) return;
                    view.dispatch(view.state.tr.setSelection(TextSelection.create(view.state.doc, target.pos + 1)));
                    view.focus();
                  });

                return host;
              },
              {
                key: `${index}:${locked ? "r" : "w"}:${slot.loaded}`,
                side: 1,
                ignoreSelection: true,
                stopEvent: () => true,
                destroy: () => release?.(),
              },
            ),
          );
        });

        return DecorationSet.create(state.doc, decorations);
      },
    },
  });
};

const replaceText = (view: EditorView, { node, pos }: Block, next: string) => {
  const from = pos + 1;
  const to = pos + node.nodeSize - 1;
  const content = next === "" ? [] : [view.state.schema.text(next)];

  view.dispatch(view.state.tr.replaceWith(from, to, content));
};
