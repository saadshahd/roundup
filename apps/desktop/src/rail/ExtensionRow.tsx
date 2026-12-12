import { For } from "solid-js";
import Puzzle from "@lucide/solid/icons/puzzle";
import { TreeItem } from "@ui-sdk/solid/tree";
import type { RailNode } from "@contracts/agent/RailNode";
import { KindGlyph } from "../ink/KindGlyph";
import { Trunks, tabStop } from "../ui/TreeView";
import { copy } from "./copy";
import type { NodeRow } from "./layout";

/** The slots an Agent row holds before its run slot, so the Extension's mark lands in the same column. */
const SLOTS_BEFORE = ["report", "todos", "changes", "restart"] as const;

type Extension = Extract<RailNode, { kind: "extension" }>;

/** EP12, U8069: an Extension's Mode under MODES: its icon, its name, and the Blocked mark while its process is down. It selects as any Mode row does. */
export const ExtensionRow = (props: { row: NodeRow; tabbable: boolean; onOpen: () => void; sortRef: (element: HTMLElement | undefined) => void }) => {
  let element: HTMLDivElement | undefined;

  const node = (): Extension => {
    const current = props.row.node;

    if (current.kind !== "extension") throw new TypeError(current.kind);

    return current;
  };

  const down = () => node().state === "stopped";

  const choose = (event: MouseEvent) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    element?.focus({ preventScroll: true });
    props.onOpen();
  };

  return <TreeItem value={node().id} class="rail-row row-wash" data-id={node().id} data-mode="true" data-extension="true"
    aria-label={[node().name, copy.modeWord, ...(down() ? [copy.blocked] : [])].join(copy.comma)}
    style={{ "--tree-depth": props.row.depth, "--indent": `calc(${props.row.depth} * var(--rail-step) + var(--rail-inset))` }}
    onClick={choose} ref={el => { element = el; props.sortRef(el); }} render={tabStop(() => props.tabbable)}>
    <Trunks depth={props.row.depth} trail={props.row.trail} stem={false} />
    <p class="line">
      <span class="row-state"><Puzzle size={16} aria-hidden="true" /></span>
      <span class="name-group"><span class="name">{node().name}</span></span>
      <span class="row-tail">
        <For each={SLOTS_BEFORE}>{slot => <span class="action-slot" data-slot={slot} />}</For>
        <span class="action-slot" data-slot="run">{down() ? <KindGlyph kind="blocked" label={copy.blocked} /> : <KindGlyph kind="idle" decorative />}</span>
        <span class="action-slot" data-slot="more" />
      </span>
      <span class="row-age" />
    </p>
  </TreeItem>;
};
