import { For, Show } from "solid-js";
import type { MenuItem } from "@contracts/extension_board/MenuItem";
import { KeyChip } from "../keys/KeyChip";
import { shortcutLabel } from "../keys/chords";
import { Menu, createContextMenu } from "../ui/Menu";
import { drawMark } from "./parts";

export const panelMenu = () => createContextMenu<string>();

export type PanelMenuController = ReturnType<typeof panelMenu>;

type Drawn = Exclude<MenuItem, { kind: "separator" }>;

const Face = (props: { item: Drawn }) => <>
  <Show when={props.item.mark}>{mark => <span class="panel-item-mark">{drawMark(mark())}</span>}</Show>
  <span class="panel-item-label">{props.item.label}</span>
  {props.item.kind === "action" && props.item.note ? <span class="panel-item-note">{props.item.note}</span> : null}
  {props.item.kind === "action" && props.item.key ? <span class="panel-item-key" aria-hidden="true"><KeyChip keys={shortcutLabel(props.item.key)} /></span> : null}
</>;

const plain = (item: Drawn) => item.mark ? undefined : "";

const Items = (props: { items: readonly MenuItem[] }) =>
  <For each={props.items}>{item => {
    if (item.kind === "separator") return <Menu.Separator />;

    if (item.kind === "submenu") return <Menu.Sub><Menu.SubTrigger class="panel-item" data-plain={plain(item)}><Face item={item} /></Menu.SubTrigger><Menu.SubContent class="app-menu panel-submenu"><Items items={item.items} /></Menu.SubContent></Menu.Sub>;

    return <Menu.Item class="panel-item" value={item.id} data-plain={plain(item)}><Face item={item} /></Menu.Item>;
  }}</For>;

export const PanelMenu = (props: { controller: PanelMenuController; items: readonly MenuItem[]; onChoose: (id: string) => void; restore: () => HTMLElement | undefined }) =>
  <Menu.Root controller={props.controller} onAction={props.onChoose} finalFocusEl={() => props.restore()}>
    <Menu.Content class="panel-menu"><Items items={props.items} /></Menu.Content>
  </Menu.Root>;
