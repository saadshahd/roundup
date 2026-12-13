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

/** U2694a: one item of a menu model. `run` stays in the webview; only the rest crosses to the host. */
export type MenuEntry = {
  id: string;
  label: string;
  /** The chord as `keys/chords.ts` shows it: one-step native accelerator or separate sequence hint. */
  shortcut?: string | undefined;
  group?: MenuItem["group"];
  checked?: boolean;
  enabled?: boolean;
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

// U4322a: stable action ids, shared by every producer; child order remains the producer's.
const groups = [
  ["open", "reply", "dismiss", "recover"],
  ["start-now", "dequeue", "move-up", "move-down"],
  ["start", "pick-up", "restart", "call-it-a-day", "normal", "yolo", "hand-off", "stop", "disconnect-phone", "resume"],
  ["complete"],
  ["folder", "editor", "send", "copy-link", "copy"],
  ["rename", "alerts", "no-phone-access", "clear", "mode-prompt", "assign", "make-yours", "move", "move-up", "move-down", "make-workstream", "save-as-mode", "share"],
  ["add"],
  ["remove", "delete", "close"],
];

const applicable = (entries: MenuEntry[]): MenuEntry[] => entries.flatMap(entry => {
  if (entry.enabled === false) return [];

  if (!entry.children) return [entry];
  const children = applicable(entry.children);

  return children.length ? [{ ...entry, children }] : [];
});

/** U4322a/b: project applicable groups, then dispatch only a chosen leaf on the captured object. */
export const contextMenu = async (app: Pick<App, "showContextMenu">, model: MenuEntry[], x: number, y: number): Promise<void> => {
  const queue = model.some(entry => entry.id === "dequeue");

  const ordered = groups.flatMap((ids, index) => ids.flatMap(id => {
    if ((id === "move-up" || id === "move-down") && (queue ? index !== 1 : index !== 5)) return [];

    return model.flatMap(entry => entry.id === id ? [{ ...entry, group: String(index) }] : []);
  }));

  const known = new Set(groups.flat());
  const entries = applicable([...ordered, ...model.filter(entry => !known.has(entry.id))]);
  const chosen = await app.showContextMenu(entries.map(wire), x, y);
  const entry = chosen === null ? undefined : find(entries, chosen);

  if (entry && !entry.children) await entry.run?.();
};

/** LK1: the kinds a link names. */
type Link = { kind: "pad" | "todo" | "agent" | "workstream" | "terminal"; id: string | number }
  | { kind: "deliverable"; id: string; project: string };

/** LK1: `roundup://<kind>/<id>?project=<key>`. */
const linkOf = async (app: AppSeam, target: Link): Promise<{ kind: "available"; url: string } | { kind: "unavailable"; cause: string }> => {
  if (target.kind === "deliverable") {
    const resolved = await app.rpc("deliverable.resolve", { project: target.project, id: target.id });

    if (resolved.kind === "unavailable") return { kind: "unavailable", cause: copy.deliverableUnavailable[resolved.cause] };

    return { kind: "available", url: copy.linkUrl(target.kind, encodeURIComponent(target.id), encodeURIComponent(target.project)) };
  }

  return { kind: "available", url: copy.linkUrl(target.kind, encodeURIComponent(String(target.id)), encodeURIComponent(await projectKeyOf(app))) };
};

/** U2694c: Copy Link and Send to Agent ▸ for one object; `nodes` are the Project's Rail nodes in order, `fail` shows U80's line. */
export const linkEntries = (
  app: AppSeam,
  target: Link,
  nodes: readonly RailNode[],
  running: (node: RailNode) => boolean,
  fail: (message: string) => void,
  copied: () => void = () => {},
  feedback?: ReturnType<typeof createCopyFeedback>,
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

/** Text and emulator gestures belong to their editor, including text inside an object's row. */
export const textTarget = (target: EventTarget | null): boolean => target instanceof Element && (
  target.closest('.pane-screen, .bubble-body, input, textarea, [contenteditable], .pad-editor, .diff-content, pre, code') !== null
  || getComputedStyle(target).userSelect === "text"
);

/** U421, U2694e: a right-button press that moves this far (CSS pixels) is a Pull; short of it, a click. */
export const PULL_DISTANCE = 8;

/**
 * U2694e: a right-click is a click. Called from an object's `contextmenu`: the browser's menu never shows, and `open` runs at the release of a press that never reached `PULL_DISTANCE`.
 * A Pull stops its own release (U421), so a drag past the distance opens nothing.
 */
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
