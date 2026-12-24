import Puzzle from "@lucide/solid/icons/puzzle";
import { TreeItem } from "@ui-sdk/solid/tree";
import type { RailNode } from "@contracts/agent/RailNode";
import { extensionLabel } from "../extensions/label";
import { Trunks, tabStop } from "../ui/TreeView";
import { openOnRelease } from "../ui/contextMenu";
import { copy } from "./copy";
import type { NodeRow } from "./layout";

type Extension = Extract<RailNode, { kind: "extension" }>;

export const ExtensionRow = (props: { row: NodeRow; tabbable: boolean; onOpen: () => void; onOpenMenu: (x: number, y: number) => void; sortRef: (element: HTMLElement | undefined) => void }) => {
  let element: HTMLDivElement | undefined;

  const node = (): Extension => {
    const current = props.row.node;

    if (current.kind !== "extension") throw new TypeError(current.kind);

    return current;
  };

  const dim = () => node().state === "stopped" || node().state === "refused";
  const stateWord = () => (node().state === "stopped" ? copy.stopped : node().state === "refused" ? copy.refused : undefined);

  const choose = (event: MouseEvent) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    element?.focus({ preventScroll: true });
    props.onOpen();
  };

  return <TreeItem value={node().id} class="rail-row row-wash" data-id={node().id} data-mode="true" data-extension="true"
    aria-label={[extensionLabel(node().name), copy.modeWord, ...(stateWord() ? [stateWord()] : [])].join(copy.comma)}
    data-dim={dim() ? "" : undefined}
    style={{ "--tree-depth": props.row.depth, "--indent": `calc(${props.row.depth} * var(--rail-step) + var(--rail-inset))` }}
    onContextMenu={(press: MouseEvent) => openOnRelease(press, props.onOpenMenu)}
    onClick={choose} ref={el => { element = el; props.sortRef(el); }} render={tabStop(() => props.tabbable)}>
    <Trunks depth={props.row.depth} trail={props.row.trail} stem={false} />
    <p class="line">
      <span class="row-state"><Puzzle size={16} aria-hidden="true" /></span>
      <span class="name-group"><span class="name">{extensionLabel(node().name)}</span></span>
    </p>
  </TreeItem>;
};
