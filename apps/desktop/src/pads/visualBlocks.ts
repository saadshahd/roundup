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
  replace(text: string): void;
  place?(): BlockPlace;
};

export type BlockPlace = { n: number; heading: string | null };

export type VisualMount = (host: HTMLElement, context: VisualContext) => () => void;

export type VisualKind = {
  mount: VisualMount;
  textWhenFocused: boolean;
  fullScreen?: boolean;
  wheelSurface?: string;
};

type Block = { node: DocumentNode; pos: number; kind: VisualKind };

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

export const notDrawn = (failure: Error) => copy.notDrawn(failure.message.split("\n")[0] ?? "");

const mountOrShow = (mount: VisualMount, host: HTMLElement, context: VisualContext) => {
  try {
    return mount(host, context);
  } catch (thrown) {
    if (!(thrown instanceof Error)) throw thrown;

    return showUnreadable(host, context.text, notDrawn(thrown));
  }
};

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

const wheelOnFocus = (host: HTMLElement, stage: HTMLElement, selector: string) => {
  const surface = () => stage.querySelector<HTMLElement>(selector);
  const focused = () => surface()?.matches(":focus-within") === true;
  const free = () => stage.classList.contains("is-full");

  const inside = (target: EventTarget | null) => {
    const node = surface();

    return node !== null && target instanceof Node && node.contains(target);
  };

  // listener-owner: the stage belongs to this widget, which the Pad drops with it.
  stage.addEventListener(
    "wheel",
    (event) => {
      if (!free() && !focused() && inside(event.target)) event.stopPropagation();
    },
    { capture: true, passive: true },
  );
  // listener-owner: the host belongs to this widget, which the Pad drops with it.
  host.addEventListener(
    "pointerdown",
    (event) => {
      const node = surface();

      if (!node || !(event.target instanceof Node) || !node.contains(event.target)) {
        if (focused() && document.activeElement instanceof HTMLElement) document.activeElement.blur();

        return;
      }

      if (!node.hasAttribute("tabindex")) node.tabIndex = -1;

      if (!focused()) node.focus({ preventScroll: true });
    },
    true,
  );
  // listener-owner: as above.
  stage.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" || event.defaultPrevented || free() || !focused() || !(document.activeElement instanceof HTMLElement)) return;
    document.activeElement.blur();
  });
};

export const visualBlocks = (
  kinds: ReadonlyMap<string, VisualKind>,
  readonly: () => boolean,
  resolvePlace?: (place: BlockPlace) => BlockPlace,
) => {
  const slots = new Map<number, { loaded: string; own: string }>();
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

        const blocks = blocksOf(state.doc, kinds);

        blocks.forEach((block, index) => {
          const text = block.node.textContent;
          const resolved = resolvePlace ? resolvePlace(placeOf(state.doc, blocks, index)) : null;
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

                if (block.kind.wheelSurface) wheelOnFocus(host, stage, block.kind.wheelSurface);

                const unmount = mountOrShow(block.kind.mount, stage, {
                  text: slot.loaded,
                  readonly: locked,
                  replace: (next) => {
                    const target = blocksOf(view.state.doc, kinds)[index];

                    if (!target || target.node.textContent === next) return;
                    slot.own = next;
                    replaceText(view, target, next);
                  },
                  place: () => {
                    const local = placeOf(view.state.doc, blocksOf(view.state.doc, kinds), index);

                    return resolvePlace ? resolvePlace(local) : local;
                  },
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
                key: `${index}:${locked ? "r" : "w"}:${resolved ? `${resolved.n}:${resolved.heading ?? ""}:` : ""}${slot.loaded}`,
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
