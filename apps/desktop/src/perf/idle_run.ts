import { createEffect, createRoot, createSignal } from "solid-js";
import type { ConnectedProject } from "../state/connectedProject";
import { createXtermEmulators } from "../terminal/emulator";
import { createIdleEvidence } from "./idle";
import type { IdleEvidence } from "./idle";

/** No driver, spawning, typing or scheduling: the parent prepares the isolated Project and selection. */
export const createIdleRun = (send: ((record: IdleEvidence) => Promise<void>) | undefined, now: () => number = () => performance.now()) => {
  if (!send) throw new Error("R24 native evidence sink is unavailable");

  const evidence = createIdleEvidence(document, window, now, send);

  const createEmulator = createXtermEmulators({
    input() {}, encoding() {}, encoded() {}, arrived() {}, written() {}, rendered() {},
    renderer: evidence.renderer,
  });

  Object.defineProperty(window, "__roundupIdleEvidence", { configurable: true, value: () => {
    const checkpoint = evidence.checkpoint();

    evidence.stop();

    return checkpoint;
  } });
  // R11183f: the observer spawns its Agents after the Project opens, so select the first Agent with a Terminal once it appears.
  const [connection, setConnection] = createSignal<ConnectedProject | null>(null);
  let chosen = false;

  const unwatch = createRoot(done => {
    createEffect(() => {
      const open = connection();
      const target = open?.rail.nodes.find(node => node.kind === "agent" && node.terminal_id !== null);

      return open && target ? { open, target: target.id } : null;
    }, next => {
      if (!next || chosen) return;

      chosen = true;
      queueMicrotask(unwatch);
      next.open.rail.select(next.target);
    });

    return done;
  });

  return {
    flush: evidence.flush,
    stop: evidence.stop,
    createEmulator,
    selected: evidence.selected,
    prepare(open: ConnectedProject) {
      setConnection(current => current ?? open);
    },
  };
};
