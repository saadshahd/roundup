import type { JSX } from "@solidjs/web";
import { children, flush, onCleanup, type ChildrenReturn } from "solid-js";
import { copy } from "./copy";
import type { Entry } from "./entries";

export const SETTINGS_PAGES = {
  agents: copy.settingsAgents,
  terminal: copy.settingsTerminal,
  editor: copy.settingsEditor,
  shortcuts: copy.settingsShortcuts,
  appearance: copy.settingsAppearance,
  engines: copy.settingsEngines,
  alerts: copy.settingsAlerts,
  pads: copy.settingsPads,
  machines: copy.settingsMachines,
  phone: copy.settingsPhone,
  updates: copy.settingsUpdates,
  project: copy.settingsProjectPage,
} as const;

type Live = { entries: (viewed?: string | null) => Entry[]; setProject: (path: string | null) => void; setQuery: (query: string) => void; setSection: (section: string) => void; show: () => void };

let live: Live | undefined;

const marks = new Map<string, ChildrenReturn>();

export const registerSettingsPlace = (next: Live) => {
  live = next;

  return () => { if (live === next) live = undefined; };
};

export const markControls = <K extends string>(renders: Record<K, () => JSX.Element>) => {
  // SAFETY: the map keeps every key and returns one render per key.
  return Object.fromEntries(Object.entries<() => JSX.Element>(renders).map(([id, render]) => [id, () => {
    const control = render();
    const nodes = children(() => control);

    marks.set(id, nodes);
    onCleanup(() => { if (marks.get(id) === nodes) marks.delete(id); });

    return control;
  }])) as Record<K, () => JSX.Element>;
};

export const markControl = (id: string, render: () => JSX.Element): JSX.Element => markControls({ [id]: render })[id]?.() ?? null;

const focusControl = (id: string) => {
  const reach = (target: HTMLElement) => { target.focus(); target.scrollIntoView({ block: "nearest" }); };

  const find = () => marks.get(id)?.toArray().map(node => node instanceof Element ? node.querySelector<HTMLElement>("input, button, [role=combobox], [role=radio], [role=switch], textarea") : null).find(target => target !== null);
  const now = find();

  if (now) return reach(now);

  const watch = new MutationObserver(() => {
    const target = find();

    if (!target) return;
    watch.disconnect();
    reach(target);
  });

  watch.observe(document.body, { childList: true, subtree: true });
  setTimeout(() => watch.disconnect(), 2000);
};

export const goToSetting = (page: string, control: string | null, project: string | null = null): string | null => {
  const target = Object.entries(SETTINGS_PAGES).find(([name]) => name === page)?.[1];

  if (!live || !target) return copy.noSettingsPage(page);

  if (control !== null && !live.entries(project).some(entry => entry.id === control && entry.page === target)) return copy.noSettingsControl(control, target);

  if (project !== null) live.setProject(project);
  live.setQuery("");
  live.setSection(target);
  live.show();

  if (control !== null) {
    flush();
    setTimeout(() => focusControl(control));
  }

  return null;
};
