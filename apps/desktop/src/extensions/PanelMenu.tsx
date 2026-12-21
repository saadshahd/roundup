import { For } from "solid-js";
import type { MenuItem } from "@contracts/extension_board/MenuItem";
import { Menu, createContextMenu } from "../ui/Menu";

export const panelMenu = () => createContextMenu<string>();

export type PanelMenuController = ReturnType<typeof panelMenu>;

const Items = (props: { items: readonly MenuItem[] }) =>
  <For each={props.items}>{item => {
    if (item.kind === "separator") return <Menu.Separator />;

    if (item.kind === "submenu") return <Menu.Sub><Menu.SubTrigger>{item.label}</Menu.SubTrigger><Menu.SubContent class="app-menu"><Items items={item.items} /></Menu.SubContent></Menu.Sub>;

    return <Menu.Item value={item.id}>{item.label}</Menu.Item>;
  }}</For>;

export const PanelMenu = (props: { controller: PanelMenuController; items: readonly MenuItem[]; onChoose: (id: string) => void; restore: () => HTMLElement | undefined }) =>
  <Menu.Root controller={props.controller} onAction={props.onChoose} finalFocusEl={() => props.restore()}>
    <Menu.Content class="panel-menu"><Items items={props.items} /></Menu.Content>
  </Menu.Root>;
