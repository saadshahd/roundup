import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, vi } from "vitest";
import type { ChangedFile } from "@contracts/agent/ChangedFile";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { OwnedChanges } from "@contracts/agent/OwnedChanges";
import { mountRail } from "../rail/railFixture";
import { agent, event } from "../testing/nodes";
import { fakeEmulators } from "../terminal/paneHarness";
import { copy } from "./copy";
import { mountControl } from "./harness";
import { COMPARISON, openChanges, openFirstModule, take } from "./noteHarness";

class IdleObserver { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }

export const scrolls = new Map<Element, number[]>();

export const offsets = new WeakMap<Element, number>();

const plain = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop");

export const there = <T,>(value: T | null | undefined): T => {
  if (value === null || value === undefined) throw new Error("expected the element to be there");

  return value;
};

export const written = (scroller: Element | null): number[] => scrolls.get(there(scroller)) ?? [];

export const scrolledTo = (scroller: Element | null) => written(scroller).at(-1);

export const file = (path: string): ChangedFile => ({ path, status: "modified", line: 1, counts: { added: 1, removed: 1 }, blob: null });

export const THREE = [file("a.ts"), file("b.ts"), file("c.ts")];

export const MODS = [file("a/x.ts"), file("b/x.ts"), file("c/x.ts")];

export const text = (revision: string, body: string) => ({ kind: "text", revision, text: body }) as const;

export const comparison = (path: string, over: Partial<FileComparison> = {}): FileComparison => ({ ...COMPARISON, oldPath: path, newPath: path, ...over });

const SIXTY = Array.from({ length: 60 }, (_, index) => "line " + (index + 1));

export const multi = (path: string, revision = "one") => comparison(path, {
  old: text("multi-old", SIXTY.join("\n") + "\n"),
  new: text("multi-" + revision, SIXTY.flatMap((line, index) => index === 2 || index === 44 ? [line + " edited"] : index === 19 ? [line, "added"] : [line]).join("\n") + "\n"),
});

let project = 0;

export const fresh = () => {
  project += 1;

  return "/p" + project;
};

export type Listing = { files: ChangedFile[] };

export const landed = async (changed: () => Listing | Promise<Listing>, answer: (path: string) => FileComparison | Promise<FileComparison> = path => comparison(path), before?: (app: Awaited<ReturnType<typeof mountControl>>["app"]) => void) => {
  const mounted = await mountControl(changed, fresh());

  mounted.app.handlers["agent.compareFile"] = ({ path }) => answer(path);
  before?.(mounted.app);
  await openChanges();
  await screen.findByRole("region", { name: copy.changes });
  await new Promise(resolve => setTimeout(resolve));

  return mounted;
};

export const open = async (changed: () => Listing | Promise<Listing>, answer?: (path: string) => FileComparison | Promise<FileComparison>) => {
  const mounted = await landed(changed, answer);

  await openFirstModule();

  return mounted;
};

export const region = () => screen.getByRole("region", { name: copy.changes });

export const press = (key: string, target: Element = region()) => fireEvent.keyDown(target, { key });

export const slot = () => region().querySelector<HTMLElement>(".module-slot");

export const scroller = () => slot()?.querySelector<HTMLElement>(".module-scroll") ?? null;

export const section = (path: string) => [...slot()?.querySelectorAll<HTMLElement>(".module-file") ?? []].find(each => each.dataset.path === path) ?? null;

export const openPaths = () => [...slot()?.querySelectorAll<HTMLElement>(".module-file") ?? []].map(each => each.dataset.path);

export const showing = (path: string) => waitFor(() => expect(openPaths()).toContain(path));

export const isOpen = (path: string) => { expect(openPaths()).toContain(path); };

export const drawnIn = (path?: string) => [...(path ? section(path) : slot())?.querySelectorAll("diffs-container") ?? []];

export const content = (path: string) => section(path)?.querySelector<HTMLElement>(".diff-content") ?? null;

export const lineKinds = (path?: string) => [...new Set(drawnIn(path).flatMap(each => [...each.shadowRoot?.querySelectorAll("[data-line-type]") ?? []]).map(line => line.getAttribute("data-line-type")))];

const selectedLines = (path?: string) => drawnIn(path).flatMap(each => [...each.shadowRoot?.querySelectorAll("[data-selected-line]") ?? []]);

const hasLines = (path?: string) => { expect(lineKinds(path).length).toBeGreaterThan(0); };

export const linesDrawn = (path?: string) => waitFor(() => { hasLines(path); });

export const drawn = (path?: string) => waitFor(() => {
  hasLines(path);
  expect(selectedLines(path).length).toBeGreaterThan(0);
});

export const at = (side: "old" | "new", line: number) => ({ side, line });

export const marks = (want: { side: "old" | "new"; line: number }, path?: string) => waitFor(() => {
  const marked = selectedLines(path).map(element => ({ line: Number(element.getAttribute("data-line")), deleted: element.getAttribute("data-line-type") === "change-deletion" }));

  expect(marked).toContainEqual({ line: want.line, deleted: want.side === "old" });
});

export const scrolled = () => fireEvent.scroll(there(scroller()));

export const moduleRow = (name: string) => there(region().querySelector<HTMLElement>(`[data-row="module"][data-key="m:${name}"]`));

export const treeFocus = () => document.activeElement?.closest("[data-row]")?.getAttribute("data-key");

export const absent = (query: () => HTMLElement | null) => expect(query()).toBeNull();

export const gone = (query: () => HTMLElement | null) => waitFor(() => absent(query));

export const closeButton = () => screen.getByRole("button", { name: copy.closeChanges });

export const calls = (app: { calls: { method: string }[] }, method: string) => app.calls.filter(call => call.method === method).length;

export const owning = (files: ChangedFile[]): OwnedChanges => ({ groups: [{ repo: "/p", checkout: "/p", branch: "main", base: "main", base_commit: "1111111", files }] });

export const mountRailWith = (owned: (id: string) => OwnedChanges) => mountRail([agent("a", "idle", "ready"), agent("b", "idle", "ready")], [], () => null, () => false, { pane: fakeEmulators().factory }, [], { name: "p", path: fresh() }, app => {
  app.handlers["agent.ownedChanges"] = ({ id }) => owned(id);
  app.handlers["agent.compareFile"] = ({ path }) => multi(path);
});

export const edited = (app: Awaited<ReturnType<typeof mountRailWith>>["app"], id: string) => app.emit(event({ name: "agent.toolCall", data: { id, call: { tool: "Edit", arguments: "{}", state: "done", started: 0 } } }));

export const fileRows = () => [...region().querySelectorAll<HTMLElement>('[data-row="file"]')].map(row => row.dataset.path);

export const noiseRows = () => [...region().querySelectorAll<HTMLElement>('[data-row="noise"]')];

export const moduleKeys = () => [...region().querySelectorAll<HTMLElement>('.changes-tree [data-row="module"]')].map(row => row.dataset.key);

export const takeNoise = async (path: string) => {
  for (const folded of region().querySelectorAll<HTMLElement>('[data-row="noise"][aria-expanded="false"]')) press("ArrowRight", folded);
  take(await waitFor(() => there(region().querySelector<HTMLElement>('[data-row="file"][data-path="' + path + '"]'))));
};

export const counted = (path: string, added: number, removed: number): ChangedFile => ({ path, status: "modified", line: 1, counts: { added, removed }, blob: null });

export const lensGroup = () => within(screen.getByRole("radiogroup", { name: copy.lens }));

export const tabNamed = (name: string) => new RegExp(`^${name} \\d+$`);

export const lensNow = () => Object.values(copy.lenses).find(name => lensGroup().queryByRole("radio", { name: tabNamed(name), checked: true }));

export const chooseLens = async (name: string) => {
  fireEvent.click(lensGroup().getByRole("radio", { name: tabNamed(name) }));
  await waitFor(() => expect(lensNow()).toBe(name));
};

export const switchedTo = async (name: string) => {
  const before = slot();

  await chooseLens(name);
  await waitFor(() => expect(slot()).not.toBe(before));
};

export const pane = () => screen.getByRole("region", { name: copy.overview });

export const setUpView = () => {
  beforeEach(() => {
    vi.stubGlobal("IntersectionObserver", IdleObserver);
    scrolls.clear();
    Object.defineProperty(Element.prototype, "scrollTop", {
      configurable: true,
      get(this: Element) { return offsets.get(this) ?? 0; },
      set(this: Element, top: number) { offsets.set(this, top); scrolls.set(this, [...scrolls.get(this) ?? [], top]); },
    });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();

    if (plain) Object.defineProperty(Element.prototype, "scrollTop", plain); else Reflect.deleteProperty(Element.prototype, "scrollTop");
  });
};
