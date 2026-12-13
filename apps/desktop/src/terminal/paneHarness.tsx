import type { Screens } from "./screens";
import { render } from "@solidjs/testing-library";
import { expect, vi } from "vitest";
import { flush, type Accessor } from "solid-js";
import type { DaemonExit } from "../app/seam";
import type { RailNode } from "@contracts/agent/RailNode";
import type { TerminalInfo } from "@contracts/terminal/TerminalInfo";
import { createFakeApp } from "../testing/fakeApp";
import type { FakeApp } from "../testing/fakeApp";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import type { ConnectedProject } from "../state/connectedProject";
import { Rail } from "../rail/Rail";
import { ToastHost } from "../testing/toastHost";
import { Pane } from "./Pane";
import { WritingContext, type Writing } from "../state/writing";
import type { Emulator, EmulatorFactory, Size, ViewRows } from "./emulator";
import type { Printed } from "./links";

type FakeEmulator = Emulator & {
  written: Uint8Array[];
  host: HTMLElement | null;
  /** What `show` and `fit` answer. */
  size: Size;
  /** What `setCrop` was last given. */
  crop: Size;
  fits: number;
  fontSize: number;
  disposed: boolean;
  parked: boolean;
  type(bytes: Uint8Array): void;
  selectedText: string;
  select(text: string): void;
  /** Simulates a Cmd+click on a link or path the Terminal printed. */
  clickLink(printed: Printed): void;
  pasted: string[];
  scrollsToBottom: number;
  /** Every Find step the pane asked for, and whether the fake reports a match. */
  finds: [string, boolean][];
  matches: boolean;
  /** Simulates the user scrolling the view, as a wheel or drag would. */
  scroll(atBottom: boolean): void;
  /** Simulates a drawn frame with this row grid. */
  draw(rows: ViewRows): void;
  /** U7889a: the text of each view row; `frame()` then reports a drawn frame. */
  screenLines: string[];
  frame(): void;
  /** U8004a: the program in the Terminal writes `text` to the clipboard through OSC 52. */
  programCopy(text: string): Promise<void>;
};

export const fakeEmulators = () => {
  const made = new Map<string, FakeEmulator>();

  const factory: EmulatorFactory = (id, copy) => {
    let inputListener: (bytes: Uint8Array) => void = () => {};

    let linkListener: (printed: Printed) => void = () => {};

    let scrollListener: () => void = () => {};

    let rowsListener: (rows: ViewRows) => void = () => {};

    let bottom = true;

    let frameListener: () => void = () => {};

    let screenEl: HTMLElement | null = null;

    const emulator: FakeEmulator = {
      bind: next => { made.delete(id); id = next; made.set(id, emulator);

 if (screenEl) { screenEl.textContent = id; screenEl.dataset.terminal = id; } },
      prepare: async host => emulator.show(host, false),
      written: [],
      host: null,
      size: { cols: 100, rows: 30 },
      crop: { cols: 0, rows: 0 },
      setCrop: (crop: Size) => { emulator.crop = crop; },
      fits: 0,
      fontSize: 13,
      setFontSize: (size: number) => { emulator.fontSize = size; },
      disposed: false,
      parked: false,
      park: () => { emulator.parked = true; },
      selectedText: "",
      select: (text) => { emulator.selectedText = text; },
      clickLink: (printed) => linkListener(printed),
      pasted: [],
      scrollsToBottom: 0,
      finds: [],
      matches: true,
      find: (query, backwards = false) => {
        emulator.finds.push([query, backwards]);

        return emulator.matches;
      },
      write: (bytes, parsed) => {
        if (bytes.length > 0) emulator.written.push(bytes);
        parsed?.();
      },
      setSize: (size) => { emulator.size = size; },
      reset: () => { emulator.written = []; },
      onInput: (next) => {
        inputListener = next;
      },
      onLink: (next) => {
        linkListener = next;
      },
      selection: () => emulator.selectedText,
      turns: () => [],
      screenLines: [],
      programCopy: async (text) => { await copy?.(text); },
      playLines: (printed) => emulator.screenLines.flatMap((text, row) => printed.includes(text.trim()) ? [{ row, span: 1, command: text.trim() }] : []),
      onFrame: (next) => { frameListener = next; },
      frame: () => frameListener(),
      selectTurn: () => {},
      paste: (text) => {
        emulator.pasted.push(text);
        inputListener(new TextEncoder().encode(text));
      },
      onScroll: (next) => {
        scrollListener = next;
      },
      onRows: (next) => {
        rowsListener = next;
      },
      show: (host, focus = true) => {
        emulator.host = host;
        emulator.parked = false;

        screenEl = document.createElement("div");

        screenEl.textContent = id;
        screenEl.tabIndex = 0;
        screenEl.dataset.terminal = id;
        host.replaceChildren(screenEl);

        if (focus) screenEl.focus();

        return emulator.size;
      },
      fit: () => {
        emulator.fits += 1;

        return emulator.size;
      },
      focus: () => screenEl?.focus(),
      isAtBottom: () => bottom,
      scrollToBottom: () => {
        emulator.scrollsToBottom += 1;
        bottom = true;
      },
      dispose: () => {
        emulator.disposed = true;
      },
      type: (bytes) => inputListener(bytes),
      scroll: (atBottom) => {
        bottom = atBottom;
        scrollListener();
      },
      draw: (rows) => rowsListener(rows),
    };

    made.set(id, emulator);

    return emulator;
  };

  return { factory, made };
};

/** Resolves once the Terminal's output subscription is installed, so what it prints next reaches the pane. */
export const subscribed = (app: FakeApp, id: string): Promise<void> =>
  vi.waitFor(() => expect(app.outputSubscriptions.some((subscription) => subscription.id === id && !subscription.released)).toBe(true));

type Mounted = {
  app: FakeApp;
  connected: ConnectedProject;
  emulators: ReturnType<typeof fakeEmulators>["made"];
  container: HTMLElement;
  screens: () => Screens;
};

/** A ConnectedProject whose Rail holds `tree` and whose Daemon lists `terminals`, with no Pane rendered. */
export const connectFakeProject = async (
  tree: RailNode[],
  terminals: TerminalInfo[] = [],
  now = 0,
  daemonExit: Accessor<DaemonExit | null> = () => null,
  project = { name: "p", path: "/p" },
): Promise<{ app: FakeApp; connected: ConnectedProject }> => {
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => tree;
  app.handlers["terminal.list"] = () => terminals;
  app.handlers["terminal.write"] = () => null;
  app.handlers["terminal.resize"] = () => null;
  app.handlers["terminal.snapshot"] = () => ({ cols: 100, rows: 30, after: 0, data: "" });

  // This fixture retains no raw log; only an unchanged cut can replay without a test-supplied log.
  app.handlers["terminal.catchUp"] = ({ id, incarnation, after }) => {
    const end = app.outputPositions.get(id) ?? 0;

    return after === end
      ? { kind: "contiguous", id, incarnation, from: after, after: end, data: "" }
      : { kind: "gap", id, incarnation, from: end, after: end };
  };

  const connected = await connectProject(app, project, () => false, () => now, daemonExit);

  await connected.rail.settled();

  return { app, connected };
};

/** A Pane inside an open Project whose Rail holds `tree` and whose Daemon lists `terminals`. */
export const mountPane = async (
  tree: RailNode[],
  terminals: TerminalInfo[] = [],
  now = 0,
  daemonExit: Accessor<DaemonExit | null> = () => null,
  writing: Writing | null = null,
): Promise<Mounted> => {
  const { app, connected } = await connectFakeProject(tree, terminals, now, daemonExit);
  const { factory, made } = fakeEmulators();

  let screens: Screens | undefined;

  const { container } = render(() => (
    <ToastHost><WritingContext value={writing}><ConnectedProjectContext value={connected}>
      <Pane createEmulator={factory} screensRef={(shared) => { screens = shared; }} />
    </ConnectedProjectContext></WritingContext></ToastHost>
  ));

  flush();

  return { app, connected, emulators: made, container, screens: () => screens! };
};

/** A Rail above a Pane in one open Project, so a spawn's new row can be watched handing focus to its Terminal (U33). */
export const mountRailAndPane = async (tree: RailNode[]): Promise<Mounted> => {
  const { app, connected } = await connectFakeProject(tree);
  const { factory, made } = fakeEmulators();

  const { container } = render(() => (
    <ToastHost>
      <ConnectedProjectContext value={connected}>
        <Rail />
        <Pane createEmulator={factory} />
      </ConnectedProjectContext>
    </ToastHost>
  ));

  return { app, connected, emulators: made, container, screens: () => { throw new Error("mountRailAndPane holds no shared screens"); } };
};

export const callsTo = (app: FakeApp, method: string) =>
  app.calls.filter((call) => call.method === method).map((call) => call.params);
