import { plainFailure } from "../app/refusalCopy";
import type { createCopyFeedback } from "./CopyButton";
import { makeEventListener } from "@solid-primitives/event-listener";
import { writeText } from "../app/clipboard";
import type { RpcMethods } from "@contracts/methods";
import type { RailNode } from "@contracts/agent/RailNode";
import { railOrder } from "../state/railTopology";
import { copy } from "./copy";
import type { App, AppSeam, MenuItem } from "../app/seam";
import { projectKeyOf } from "../projectLink";
import { isDoor } from "../state/doorNode";

export type MenuEntry = {
  id: string;
  label: string;
  shortcut?: string | undefined;
  group?: MenuItem["group"];
  checked?: boolean;
  enabled?: boolean;
  listed?: boolean;
  run?: () => void | Promise<void>;
  children?: MenuEntry[];
};

const wire = (entry: MenuEntry): MenuItem => {
  const item: MenuItem = { id: entry.id, label: entry.label, enabled: entry.enabled ?? true };

  if (entry.checked !== undefined) item.checked = entry.checked;

  if (entry.group !== undefined) item.group = entry.group;

  if (entry.shortcut !== undefined) item.shortcut = entry.shortcut;

  if (entry.children !== undefined) item.children = entry.children.map(wire);

  return item;
};

const find = (entries: MenuEntry[], id: string): MenuEntry | undefined => {
  for (const entry of entries) {
    const found = entry.id === id ? entry : entry.children && find(entry.children, id);

    if (found) return found;
  }

  return undefined;
};

const groups = [
  ["open", "reply", "dismiss", "recover"],
  ["settle", "bring-back", "snooze", "start-now", "dequeue", "start", "resume", "stop", "restart", "pick-up", "hand-off", "call-it-a-day", "pick-up-all", "call-it-a-day-all", "clear-done", "move-up", "move-down"],
  ["complete"],
  ["add", "folder", "editor", "open-in", "send", "copy-link", "copy", "copy-menu", "share", "share-menu", "tokens"],
  ["rename", "regenerate-name", "clear", "assign", "make-yours", "move", "move-to-project", "continue-on", "move-to", "move-up", "move-down", "make-workstream", "save-as-mode", "alerts", "no-phone-access", "disconnect-phone", "yolo", "mode-prompt", "settings", "project-settings"],
  ["remove", "delete", "close", "close-others", "close-left", "close-right"],
];

const applicable = (entries: MenuEntry[]): MenuEntry[] => entries.flatMap(entry => {
  if (entry.enabled === false && entry.listed !== true) return [];

  if (!entry.children) return [entry];
  const children = applicable(entry.children);

  return children.length ? [{ ...entry, children }] : [];
});

export const contextMenu = async (app: Pick<App, "showContextMenu">, model: MenuEntry[], x: number, y: number): Promise<void> => {
  const queue = model.some(entry => entry.id === "dequeue");
  const tab = model.some(entry => entry.id === "project-settings");

  const ordered = groups.flatMap((ids, index) => ids.flatMap(id => {
    if ((id === "move-up" || id === "move-down") && (queue ? index !== 1 : index !== 4)) return [];

    if (tab && index === 1 && id.endsWith("-all")) return [];

    return model.flatMap(entry => entry.id === id || entry.id.startsWith(`${id}:`) ? [{ ...entry, group: String(index) }] : []);
  }));

  const bulk = tab ? model.flatMap(entry => entry.id.endsWith("-all") ? [{ ...entry, group: "4.5" }] : []) : [];
  ordered.splice(ordered.findIndex(entry => entry.group === "5"), 0, ...bulk);

  const known = new Set(groups.flat());
  const listed = (id: string) => known.has(id) || known.has(id.split(":", 1)[0] ?? id);
  const entries = applicable([...ordered, ...model.filter(entry => !listed(entry.id))]);
  const chosen = await app.showContextMenu(entries.map(wire), x, y);
  const entry = chosen === null ? undefined : find(entries, chosen);

  if (entry && !entry.children && entry.enabled !== false) await entry.run?.();
};

type Link = { kind: "pad" | "todo" | "agent" | "workstream" | "terminal"; id: string | number }
  | { kind: "deliverable"; id: string; project: string };

const linkOf = async (app: AppSeam, target: Link): Promise<{ kind: "available"; url: string } | { kind: "unavailable"; cause: string }> => {
  if (target.kind === "deliverable") {
    const resolved = await app.rpc("deliverable.resolve", { project: target.project, id: target.id });

    if (resolved.kind === "unavailable") return { kind: "unavailable", cause: copy.deliverableUnavailable[resolved.cause] };

    return { kind: "available", url: copy.linkUrl(target.kind, encodeURIComponent(target.id), encodeURIComponent(target.project)) };
  }

  return { kind: "available", url: copy.linkUrl(target.kind, encodeURIComponent(String(target.id)), encodeURIComponent(await projectKeyOf(app))) };
};

export const linkEntries = (
  app: AppSeam,
  target: Link,
  nodes: readonly RailNode[],
  running: (node: RailNode) => boolean,
  fail: (message: string) => void,
  copied: () => void = () => {},
  feedback?: ReturnType<typeof createCopyFeedback>,
  sent: () => void = () => {},
): MenuEntry[] => {
  const attempt = async (call: (link: string) => Promise<void>, verb: "copy" | "send" = "send") => {
    try {
      const link = await linkOf(app, target);

      if (link.kind === "unavailable") {
        fail(link.cause);

        return;
      }

      await call(link.url);

      if (verb === "copy") copied();
    } catch (error) {
      if (error instanceof Error) fail(verb === "copy" ? copy.copyDraftFailure(plainFailure(error)) : plainFailure(error));
      else throw error;
    }
  };

  const source = target.kind === "agent" || target.kind === "workstream" ? target.id
    : target.kind === "terminal" ? nodes.find(node => isDoor(node) && node.terminal_id === target.id && (node.kind === "agent" || node.attempt !== null))?.id : undefined;

  const children = railOrder(nodes).flatMap((agent): MenuEntry[] =>
    agent.id === source || (agent.kind !== "agent" && (!isDoor(agent) || agent.attempt === null)) || !running(agent) ? [] : [{
      id: `send:${agent.id}`,
      label: agent.name,
      run: () => attempt(async link => {
        const params: RpcMethods["message.send"]["params"] = { to: agent.id, kind: "note", body: copy.linkNote(link), replyTo: null };

        await app.rpc("message.send", params);
        sent();
      }),
    }]);

  return [
    children.length ? { id: "send", label: copy.sendToAgentMenu, children } : { id: "send", label: copy.sendToAgentMenu, enabled: false },
    { id: "copy-link", label: copy.copyLink, run: () => {
      const write = async () => {
        const link = await linkOf(app, target).catch(error => { throw new Error(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error))); });

        if (link.kind === "unavailable") throw new Error(link.cause);

        await writeText(app, target.kind === "deliverable" ? copy.linkNote(link.url) : link.url).catch(error => { throw new Error(copy.copyDraftFailure(error instanceof Error ? plainFailure(error) : String(error))); });
      };

      return feedback ? feedback.run(write, copied, error => fail(plainFailure(error)))
        : attempt(async link => { await writeText(app, target.kind === "deliverable" ? copy.linkNote(link) : link); }, "copy");
    } },
  ];
};

export const textTarget = (target: EventTarget | null): boolean => target instanceof Element && (
  target.closest('.pane-screen, .bubble-body, input, textarea, [contenteditable], .pad-editor, .diff-content, pre, code') !== null
  || getComputedStyle(target).userSelect === "text"
);

export const PULL_DISTANCE = 8;

export const openOnRelease = (press: MouseEvent, open: (x: number, y: number) => void): void => {
  if (textTarget(press.target)) return;

  press.preventDefault();

  if ((press.buttons & 2) === 0) {
    open(press.clientX, press.clientY);

    return;
  }

  const from = { x: press.clientX, y: press.clientY };

  const removers: Array<() => void> = [];
  const stop = () => { for (const remove of removers) remove(); };

  const release = (event: PointerEvent) => {
    stop();

    if (Math.hypot(event.clientX - from.x, event.clientY - from.y) < PULL_DISTANCE) open(event.clientX, event.clientY);
  };

  removers.push(
    makeEventListener(document, "pointerup", release),
    makeEventListener(window, "pointerdown", stop, true),
    makeEventListener(window, "blur", stop),
    makeEventListener(window, "pointercancel", stop, true),
  );
};
