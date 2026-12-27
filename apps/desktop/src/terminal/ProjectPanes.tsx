import { provideFocusTarget } from "../keys/focus";
import { createEffect, createRoot, createSignal, For, getOwner, onCleanup, onSettled, runWithOwner, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { projectMessageQueue, ToastQueueContext, type MessageQueue } from "../ink/messageToast";
import { Pane } from "./Pane";
import { doorTerminalId } from "../state/doorNode";
import { ConnectedProjectContext } from "../state/connectedProject";
import type { ConnectedProject } from "../state/connectedProject";
import type { EmulatorFactory } from "./emulator";
import { isOneEngineEnabled, lazyXtermEmulators } from "./lazyEmulator";
import type { Screens } from "./screens";

type Options = {
  active: () => string | null;
  toasts: MessageQueue;
  connectionOf: (path: string) => ConnectedProject | undefined;
  createEmulator: (path: string) => EmulatorFactory | undefined;
  observeTerminal: (path: string, id: string | null) => void;
  arrival: (path: string) => ((move: () => void) => boolean) | undefined;
  focusPane: () => void;
  notice: () => string | null;
  openObject: (url: string, surface: string) => void;
  over: (active: () => boolean) => JSX.Element;
  header: (active: () => boolean) => JSX.Element;
};

export const createProjectPanes = (options: Options) => {
  const [screens, setScreens] = createSignal<ReadonlyMap<string, Screens>>(new Map(), { ownedWrite: true });

  const [shown, setShown] = createSignal<string[]>([]);

  createEffect(() => {
    const active = options.active();
    const kept = untrack(shown);
    const next = kept.filter(path => options.connectionOf(path));

    if (active !== null && options.connectionOf(active) && !next.includes(active)) next.push(active);

    return next.length !== kept.length || next.some((path, index) => path !== kept[index]) ? next : undefined;
  }, next => { if (next) setShown(next); });

  const setScreen = (path: string, shared: Screens | undefined) => setScreens(known => {
    const next = new Map(known);

    if (shared) next.set(path, shared);
    else next.delete(path);

    return next;
  });

  const selectedTerminal = (open: ConnectedProject) => doorTerminalId(open.rail.nodes.find(node => node.id === open.rail.selected()));

  createEffect(options.active, (_, left) => {
    const open = left && isOneEngineEnabled() ? options.connectionOf(left) : undefined;
    const id = open && selectedTerminal(open);

    if (left && id) screens().get(left)?.hide(id);
  });

  const focusSelected = (open: ConnectedProject, otherwise: () => void) => {
    const id = selectedTerminal(open);

    if (id) screens().get(open.project.path)?.emulatorFor(id).focus();
    else otherwise();
  };

  let views: EmulatorFactory | undefined;

  const emulatorsOf = (path: string) => isOneEngineEnabled() ? views ??= lazyXtermEmulators() : lazyXtermEmulators(path);

  const pane = (open: ConnectedProject) => {
    const path = open.project.path;
    const tracked = options.createEmulator(path) ?? emulatorsOf(path);
    const active = () => options.active() === path;
    const owner = getOwner();

    onCleanup(() => setScreen(path, undefined));

    let host: HTMLDivElement | undefined;

    onSettled(() => {
      if (!host) return;

      const watcher = new MutationObserver(() => { if (!host?.hasAttribute("data-inactive")) screens().get(path)?.redraw(); });

      watcher.observe(host, { attributes: true, attributeFilter: ["data-inactive"] });

      return () => watcher.disconnect();
    });

    createEffect(active, now => {
      if (!now) return;

      const arrived = options.arrival(path);

      if (arrived) queueMicrotask(() => arrived(() => focusSelected(open, options.focusPane)));

      return runWithOwner(owner, () => createRoot(dispose => {
        provideFocusTarget("pane.terminal", () => host?.querySelector<HTMLElement>(".pane-screen textarea, .pane-screen [tabindex]") ?? null);

        return dispose;
      }));
    });

    return (
      <ConnectedProjectContext value={open}><ToastQueueContext value={projectMessageQueue(options.toasts, open.project.name, active)}>
        <div ref={host} class="pane-host" data-path={path} data-inactive={active() ? undefined : ""} inert={!active()}>
          <Pane active={active} over={options.over(active)} header={options.header(active)} observeTerminal={active() ? id => options.observeTerminal(path, id) : undefined} notice={open.rail.failure() ?? (active() ? options.notice() : null) ?? open.contractNotice} retryNotice={open.rail.failure() !== null ? () => void open.rail.refresh({ terminals: true }) : undefined} createEmulator={tracked} screensRef={shared => setScreen(path, shared)} openObject={options.openObject} />
        </div>
      </ToastQueueContext></ConnectedProjectContext>
    );
  };

  return {
    view: () => <For each={shown()}>{path => <Show when={options.connectionOf(path)} keyed>{open => pane(open)}</Show>}</For>,
    screensOf: (path: string): Screens | undefined => screens().get(path),
    focusSelected,
  };
};
