import type { MenuEntry } from "../../ui/contextMenu";
import { copy } from "../copy";

type Pick = { take: string; label?: (entry: MenuEntry) => string };

const child = (take: string, label?: Pick["label"]): Pick => label === undefined ? { take } : { take, label };

const text = (value: string) => () => value;

const SUBMENUS: { id: string; label: string; bands: Pick[][] }[] = [
  { id: "open-in", label: copy.openInMenu, bands: [[child("folder", text(copy.finder)), child("editor", text(copy.editorApp))]] },
  { id: "copy-menu", label: copy.copyMenu, bands: [[child("copy-link", text(copy.copyLinkWord)), child("copy:pr")], [child("copy:branch"), child("copy:path")], [child("copy:session")]] },
  { id: "share-menu", label: copy.shareWith, bands: [[child("share", text(copy.withSomeone))], [child("send:", entry => copy.sendTo(entry.label))]] },
  { id: "move-to", label: copy.moveToMenu, bands: [
    [child("move", text(copy.aWorkstream))],
    [child("move-to-project:")],
  ] },
  { id: "continue-on", label: copy.continueOn, bands: [[child("continue-on:machine:")], [child("continue-on:engine:")]] },
  { id: "settings", label: copy.settingsMenu, bands: [
    [child("alerts:", entry => copy.alertsAt(entry.label))],
    [child("no-phone-access"), child("disconnect-phone"), child("yolo")],
    [child("mode-prompt")],
  ] },
];

const ONE_LINE = new Set(["continue-on", "copy-menu"]);

const matches = (take: string, id: string) => take.endsWith(":") ? id.startsWith(take) : id === take;

export const arranged = (flat: MenuEntry[]): MenuEntry[] => {
  const pool = flat.flatMap(entry => ["send", "alerts", "move-to-project"].includes(entry.id) ? entry.children ?? [] : [entry]);

  const submenus = SUBMENUS.map(({ id, label, bands }): MenuEntry => ({
    id, label,
    children: bands.flatMap((band, at) => band.flatMap(pick => pool.flatMap(entry => (entry.enabled !== false || entry.listed === true) && matches(pick.take, entry.id) ? [{
      ...entry, group: String(at), label: pick.label === undefined ? entry.label : pick.label(entry),
    }] : []))),
  }));

  const taken = new Set(submenus.flatMap(entry => entry.children?.map(each => each.id) ?? []));

  const alone = ({ id, label, children: [only, ...more] = [] }: MenuEntry): MenuEntry[] =>
    !only ? [] : more.length > 0 || !ONE_LINE.has(id) || only.id.startsWith("continue-on:engine:") ? submenus.filter(entry => entry.id === id) : [{ ...only, id, label: id === "copy-menu" ? copy.copyLink : `${label} ${only.label}` }];

  return [...pool.filter(entry => !taken.has(entry.id)), ...submenus.flatMap(alone)];
};
