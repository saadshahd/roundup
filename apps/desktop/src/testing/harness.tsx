// U7283a: first, so the list loads before any component imports its own sheet.
import "../sheets";
import { Menu } from "../ui/Menu";
import type { MenuItem } from "../app/seam";
import { StorageRecovery } from "../window/StorageRecovery";
import { useBrowserStorage } from "../state/storage";
import { questionProbe } from "./menuProbe";
import { createRoot, createSignal, flush, For, Show } from "solid-js";
import { render } from "@solidjs/web";
import { mountTodoWorstCase } from "./todoWorstCase";
import { captureActions } from "../keys/registry";
import { App } from "../App";
import { createXtermEmulators } from "../terminal/emulator";
import type { Emulator } from "../terminal/emulator";
import { railStorage } from "../state/railStorage";
import { createReducedMotion } from "../app/reducedMotion";
import { runAxe } from "./axe";
import type { AxeResult } from "./axe";
import { runChecks } from "./checks";
import type { Checks } from "./checks";
import { createServedApp } from "./realSeam";
import { isSeedName, SEEDS, seedApp } from "./seeds";
import type { Controls } from "./seeds";
import type { AppSeam } from "../app/seam";
import { setLinkOpener } from "../pads/boxLines";
import { boxLinkOpener } from "../terminal/boxLink";
import { whenIdle } from "../app/idleChunks";
import "./todoWorstCase.styles.css";

declare global {
  interface Window {
    __fake: Controls;
    /** U6244: the Rail has no Overview row, so a lane clears the selection through the open Project. */
    __select: (id: string | null) => void;
    __question: typeof questionProbe;
    __terminals: Map<string, Emulator>;
    /** U463: cancel only the next isolated choice; no caller-supplied path. */
    __firstRun?: { cancelNextChoice: () => void };
    __checks: () => Checks;
    __axe: () => Promise<AxeResult>;
    /** Solid's `flush`: a lane that holds the page's microtasks runs the update a write queued, as a synchronous one would. */
    __flush: () => void;
  }
}


window.__question = questionProbe;

// As in `main.tsx`: the bars load after the first paint.
whenIdle(() => void import("../scrollHover").then(({ trackScrollbars }) => trackScrollbars(document)));

const root = document.getElementById("root");

if (!root) throw new Error("harness.html has no #root element");

const query = new URLSearchParams(location.search);

// N5467b's isolated native boundary fixture uses the official plugin JS adapter and
// production gate. This in-memory map makes no native filesystem claim.
if (query.has("storage-recovery")) {
  const disk = new Map<string, unknown>();
  let cache = new Map<string, unknown>();
  Object.defineProperty(window, "__TAURI_INTERNALS__", { configurable: true, value: {
    invoke: async (command: string, args: { key: string; value: unknown }) => {
      if (command === "plugin:window-bar|webview_data_path") return "/Users/you/Library/WebKit/dev.roundup.app/WebsiteData";

      if (command === "plugin:resources|close") return;

      if (command === "plugin:store|load") {
        cache = new Map(structuredClone([...disk]));

        return 1;
      }

      if (command === "plugin:store|entries") return [...cache];

      if (command === "plugin:store|set") { cache.set(args.key, args.value);

 return; }

      if (command === "plugin:store|save") {
        for (const [key, value] of cache) disk.set(key, structuredClone(value));

        return;
      }

      throw new Error(`Unexpected isolated store command: ${command}`);
    },
  } });
} else useBrowserStorage(window.localStorage);


const mount = (app: AppSeam) => {
  setLinkOpener(boxLinkOpener((target) => app.openTarget(target)));

  if (query.has("project-open")) {
    const source = window.__fake.app.opened.project;

    if (!source) throw new Error("The Project-open observer requires an open source Project");
    window.__fake.app.opened.project = { ...source, name: "Payments and reconciliation workspace" };
  }

  // Chromium has no native host menu; expose that same seam with the installed Ark primitive.
  const [nativeMenu, setNativeMenu] = createSignal<{ items: MenuItem[]; x: number; y: number; answer: (id: string | null) => void } | null>(null);

  if (query.get("menu") === "1") app.showContextMenu = (items, x, y) => new Promise(resolve => setNativeMenu({ items, x, y, answer: resolve }));

  const choose = (id: string | null) => {
    const current = nativeMenu();
    setNativeMenu(null);
    current?.answer(id);
  };

  const reducedMotion = createRoot(() => createReducedMotion((media) => window.matchMedia(media)));

  const createEmulator = query.get("renderer") === "dom"
    ? createXtermEmulators(undefined, () => { throw new Error("DOM renderer requested by observer"); })
    : createXtermEmulators();

  window.__terminals = new Map();
  const requested = new Set<string>();

  // The query is read once: prepareIdle runs in an effect, which owns no computation.
  const inspection = (open: import("../state/connectedProject").ConnectedProject) => {
    if (query.get("tabs") === "1") open.showView("terminal-tabs");
  };

  const content = () => <><App app={app} reducedMotion={reducedMotion} clock={() => Date.now()} prepareIdle={open => {
    window.__select = id => open.rail.select(id);

    if (requested.has(open.project.path)) return;
    requested.add(open.project.path);
    inspection(open);

    if (query.get("autofold") !== "1") void open.rail.settled().then(() => { for (const id of open.rail.collapsed()) open.rail.toggleCollapsed(id); });

    for (const view of query.getAll("view")) open.showView(view);

    if (query.get("items") === "1") queueMicrotask(() => {
      if (document.querySelector('.window[data-shelf="closed"]')) captureActions(document.activeElement).find(action => action.value === "action:leader:B")?.run();
    });
  }} createEmulator={(id, copy) => {
    const emulator = createEmulator(id, copy);
    const bind = emulator.bind;
    emulator.bind = next => {
      window.__terminals.delete(id);
      id = next;
      bind?.(next);
      window.__terminals.set(id, emulator);
    };

    window.__terminals.set(id, emulator);

    return emulator;
  }} />
    <Show when={nativeMenu()} keyed>{current => <Menu.Root open onAction={choose} onOpenChange={details => { if (!details.open) choose(null); }}>
      <Menu.Content anchor={{ x: current.x, y: current.y }}>
        <For each={current.items}>{item => <Menu.Item value={item.id} disabled={!item.enabled || item.children !== undefined}>{item.label}</Menu.Item>}</For>
      </Menu.Content>
    </Menu.Root>}</Show>
  </>;

  render(() => query.has("storage-recovery") ? <StorageRecovery>{content()}</StorageRecovery> : content(), root);
};

window.__checks = () => runChecks();

window.__axe = () => runAxe();

window.__flush = flush;

if (query.get("daemon") === "1") {
  // `just harness-real` (U144): the same App on a running `rupd`, so there is no `window.__fake`.
  if (query.get("seed") === "first-run") {
    let cancel = false;

    window.__firstRun = { cancelNextChoice: () => { cancel = true; } };
    mount(createServedApp(location.origin, () => {
      const result = cancel ? "cancel" : "choose";

      cancel = false;

      return result;
    }));
  } else mount(createServedApp(location.origin));
} else {
  const seed = query.get("seed") ?? "tree-40";

  if (!isSeedName(seed)) throw new Error(`unknown seed "${seed}"; one of ${SEEDS.join(", ")}`);

  const controls = seedApp(seed, Date.now());

  if (query.get("import") === "dense") {
    controls.app.handlers["project.importDiscover"] = () => ({
      candidates: Array.from({ length: 10 }, (_, index) => ({
        source: `conversation-${index}`, revision: `revision-${index}`,
        title: `調査と実装 — résumé — ${"Long conversation title ".repeat(8)}${index}`,
        cwd: `packages/${"deep-folder/".repeat(10)}destination-${index}`,
        last_activity_ms: 1_792_512_000_000n - BigInt(index * 60_000),
      })),
      excluded: [{ source: "unavailable-conversation", cause: "missingDirectory", reason: "Source unavailable: folder no longer exists.", title: null, last_activity_ms: 1700000000000n }],
    });
    controls.app.handlers["project.importCommit"] = ({ selections }) => ({
      outcomes: selections.map(({ source }, index) => index === 0
        ? { source, workstream: "backend", agent: "migrate", error: null }
        : { source, workstream: null, agent: null, error: { code: -32003, message: "Source changed. Refresh and retry.", outcome: "failed" } }),
    });
  }

  const SELECTED = new Map([["door-stopped", "first-workstream"], ["door-report", "r1"], ["earlier-run", "earlier-agent"], ["context-bar", "split-agent"]]);

  const selected = SELECTED.get(seed);

  if (selected) {
    const failure = await railStorage(controls.app.opened.project!.path).write({ selected, collapsed: [] });

    if (failure !== null) throw new Error(failure);
  }

  window.__fake = controls;
  mount(controls.app);

  if (query.get("todos") === "worst") mountTodoWorstCase(controls);
}
