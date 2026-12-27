import { CHORDS, pressOf } from "../keys/chords";
import { PATIENCE_MS } from "./keystrokes";
import { createSwitchLines, nextLayout, paintOver } from "./switch_line";

type Watch = { kind: "open" | "switch"; at: number; done: () => boolean; timer: number; entry: SwitchEntry | null };

type SwitchEntry = { value: string; outcome: "pending" | "sample" | "dropped"; line: ReturnType<ReturnType<typeof createSwitchLines>["begin"]> };

export const SWITCH_PROBE = "roundup-switch-probe";

declare global {
  interface Window {
    [SWITCH_PROBE]?: ReturnType<typeof createSwitchProbe>;
  }
}

export const createSwitchProbe = (
  now: () => number,
  root: Document = document,
  after: (ms: number, run: () => void) => number = (ms, run) => window.setTimeout(run, ms),
  cancel: (timer: number) => void = (timer) => window.clearTimeout(timer),
  painted = "",
  layout: (run: () => void) => void = nextLayout,
  paint: (run: () => void) => void = paintOver,
) => {
  const lines = createSwitchLines(now, root, layout, paint);
  const opens: number[] = [];
  const switches: number[] = [];
  const log: SwitchEntry[] = [];
  let dropped = { open: 0, switch: 0 };
  let watch: Watch | null = null;
  let armed = false;

  const finish = (): void => {
    if (!watch) return;

    cancel(watch.timer);

    const ms = now() - watch.at;

    if (watch.entry) {
      watch.entry.outcome = "sample";
      watch.entry.line.counted(ms);
    }

    (watch.kind === "open" ? opens : switches).push(ms);
    watch = null;
  };

  const begin = (kind: Watch["kind"], done: () => boolean, value = "", committed: () => HTMLElement | null = () => null): void => {
    if (watch) {
      cancel(watch.timer);
      dropped[watch.kind] += 1;

      if (watch.entry) watch.entry.outcome = "dropped";
    }

    if (kind === "switch") lines.settle();

    const at = now();
    const entry: SwitchEntry | null = kind === "switch" ? { value, outcome: "pending", line: lines.begin(at, committed) } : null;

    if (entry) log.push(entry);

    const timer = after(PATIENCE_MS, () => {
      if (watch?.at !== at) return;
      dropped[kind] += 1;

      if (entry) entry.outcome = "dropped";

      watch = null;
    });

    watch = { kind, at, done, timer, entry };
  };

  const field = (): HTMLInputElement | null => root.querySelector(".switcher input");

  const opened = (): boolean => {
    const input = field();

    return input !== null && root.activeElement === input && root.querySelector(".switcher .app-combobox-item") !== null;
  };

  const terminalOf = (value: string, frame = ""): HTMLElement | null => {
    if (value.startsWith("terminal:")) {
      const id = value.slice("terminal:".length);

      return root.querySelector<HTMLElement>(`.bubble:not([hidden])[data-bubble="${CSS.escape(id)}"] [data-terminal="${CSS.escape(id)}"]${frame}`);
    }

    return root.querySelector(`[role=treeitem][data-id="${CSS.escape(value)}"]`)?.getAttribute("aria-selected") === "true"
      ? root.querySelector<HTMLElement>(`.pane-screen [data-terminal]${frame}`)
      : null;
  };

  const shown = (value: string): boolean => terminalOf(value, painted) !== null;

  const onKey = (event: KeyboardEvent): void => {
    const leader = armed;

    armed = event.code === "KeyK" && (event.metaKey || event.ctrlKey);

    const opening = (leader && event.code === "KeyK" && !armed) || pressOf(event) === CHORDS["switcher.open"].presses[0];

    if (opening && !field()) {
      begin("open", opened);

      return;
    }

    if (event.key !== "Enter" || !field()) return;

    const value = root.querySelector(".switcher .app-combobox-item[data-highlighted]")?.getAttribute("data-value");

    if (!value || value.startsWith("action:") || shown(value)) return;

    const inPane = () => root.querySelector<HTMLElement>(".pane-screen [data-terminal]")?.dataset.terminal;
    const before = inPane();
    const terminal = value.startsWith("terminal:");

    const moved = () => terminal || inPane() !== before;

    begin("switch", () => shown(value) && moved(), value, () => (moved() ? terminalOf(value) : null));
  };

  const check = (): void => {
    if (watch?.done()) finish();

    lines.look();
  };

  const observer = new MutationObserver(check);

  const start = (): (() => void) => {
    root.defaultView?.addEventListener("keydown", onKey, true);
    root.addEventListener("focusin", check);
    observer.observe(root.body, { subtree: true, childList: true, attributes: true });

    return () => {
      root.defaultView?.removeEventListener("keydown", onKey, true);
      root.removeEventListener("focusin", check);
      observer.disconnect();
    };
  };

  return {
    start,
    samples: () => ({ open: [...opens], switch: [...switches] }),
    dropped: () => ({ ...dropped }),
    shown,
    mark: lines.mark,
    selected: lines.selected,
    log: () => log.map(({ value, outcome, line }) => ({ value, outcome, ...line.read() })),
  };
};
