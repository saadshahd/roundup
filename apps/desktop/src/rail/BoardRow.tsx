import { TreeItem } from "@ui-sdk/solid/tree";
import { FoldContent } from "../ui/FoldRow";
import { tabStop, Trunks } from "../ui/TreeView";
import { KindGlyph } from "../ink/KindGlyph";
import { copy } from "./copy";

export const BoardRow = (props: { id: string; depth: number; trail: number; selected: boolean; onOpen: () => void }) => (
  <TreeItem value={props.id} class="rail-fold row-wash" data-id={props.id} data-selected={props.selected ? "" : undefined} aria-label={copy.board}
    style={{ "--indent": `calc(${props.depth} * var(--rail-step) + var(--rail-inset))` }}
    onClick={click => { if (!click.defaultPrevented) props.onOpen(); }}
    render={tabStop(() => false)}>
    <Trunks depth={props.depth} trail={props.trail} stem={false} />
    <FoldContent label={copy.board} glyph={<KindGlyph kind="idle" decorative />} />
  </TreeItem>
);
