import type { MenuEntry } from "../../ui/contextMenu";
import { copy } from "../copy";

type Pick = { take: string; label?: (entry: MenuEntry) => string };

const child = (take: string, label?: Pick["label"]): Pick => label === undefined ? { take } : { take, label };

const text = (value: string) => () => value;

const SUBMENUS: { id: string; label: string; bands: Pick[][] }[] = [
  { id: "open-in", label: copy.openInMenu, bands: [[child("folder", text(copy.finder)), child("editor", text(copy.editorApp))]] },
  { id: "share-menu", label: copy.shareWith, bands: [[child("copy-link"), child("share", text(copy.withSomeone))], [child("send:", entry => copy.sendTo(entry.label))]] },
  { id: "move-to", label: copy.moveToMenu, bands: [
    [child("move", text(copy.aWorkstream)), child("move-to-later", text(copy.later)), child("move-back-from-later")],
    [child("move-to-project:")],
    [child("move-to-machine:", entry => entry.label.replace(copy.moveToMachine(""), ""))],
  ] },
  { id: "settings", label: copy.settingsMenu, bands: [
    [child("alerts:", entry => copy.alertsAt(entry.label))],
    [child("no-phone-access"), child("disconnect-phone"), child("yolo")],
    [child("mode-prompt")],
  ] },
];

const matches = (take: string, id: string) => take.endsWith(":") ? id.startsWith(take) : id === take;

export const arranged = (flat: MenuEntry[]): MenuEntry[] => {
  const pool = flat.flatMap(entry => ["send", "alerts", "move-to-project"].includes(entry.id) ? entry.children ?? [] : [entry]);

  const submenus = SUBMENUS.map(({ id, label, bands }): MenuEntry => ({
    id, label,
    children: bands.flatMap((band, at) => band.flatMap(pick => pool.flatMap(entry => entry.enabled !== false && matches(pick.take, entry.id) ? [{
      ...entry, group: String(at), label: pick.label === undefined ? entry.label : pick.label(entry),
    }] : []))),
  }));

  const taken = new Set(submenus.flatMap(entry => entry.children?.map(each => each.id) ?? []));

  return [...pool.filter(entry => !taken.has(entry.id)), ...submenus];
};
