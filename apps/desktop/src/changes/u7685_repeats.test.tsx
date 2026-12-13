import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { Kind } from "@contracts/Kind";
import type { ScanSpots } from "@contracts/agent/ScanSpots";
import type { Spot } from "@contracts/agent/Spot";
import { RpcError } from "../app/seam";
import { event } from "../testing/nodes";
import { copy } from "./copy";
import { answers, FLOW_FILES, flowComparison, OTHER, RUN } from "./traceFixture";
import { mountControl, WORKTREE } from "./harness";
import { openChanges, openFile, saveNote, take } from "./noteHarness";
import { calls, chooseLens, comparison, counted, drawn, drawnIn, fresh, landed, moduleKeys, moduleRow, press, setUpView, showing, text } from "./viewHarness";

setUpView();


const NEW = "pkg/src/new.ts";

const OWNED = "pkg/src/owned.ts";

const hit: Spot = { source: { kind: "repeats" }, path: NEW, start: 6, end: 22, other: { path: OWNED, start: 12, end: 30 }, stale: false };

const FILES = [NEW, "mod/b.ts", "tools/d.ts"].map(path => counted(path, 17, 17));

const lines = (change: (line: number) => string) => Array.from({ length: 40 }, (_, index) => change(index + 1)).join("\n") + "\n";

const read = (path: string): FileComparison => path === OWNED
  ? comparison(path, { status: null, old: text("o", lines(line => `owned ${line}`)), new: text("o", lines(line => `owned ${line}`)) })
  : comparison(path, { old: text("old", lines(line => `line ${line}`)), new: text("new", lines(line => line >= 6 && line <= 22 ? `line ${line} new` : `line ${line}`)) });

const found = (...spots: Spot[]): ScanSpots => ({ spots, complete: true });

const tick = (ms = 80) => new Promise(resolve => setTimeout(resolve, ms));

const deferred = <T,>() => {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>(yes => { resolve = yes; });

  return { promise, resolve };
};

const treeOpen = async (scan: (n: number) => ScanSpots | Promise<ScanSpots> = () => found(hit), files = FILES, prepare: (app: Awaited<ReturnType<typeof landed>>["app"]) => void = () => undefined) => {
  const mounted = await mountControl(() => ({ files }), fresh());
  let asked = 0;

  mounted.app.handlers["agent.compareFile"] = ({ path }) => read(path);
  mounted.app.handlers["agent.repeatScan"] = () => scan(++asked);
  prepare(mounted.app);
  await openChanges();
  await screen.findByRole("region", { name: copy.changes });

  return mounted;
};

const stamped = (path: string) => drawnIn(path).flatMap(each => [...each.shadowRoot?.querySelectorAll('[data-line][data-spot]') ?? []]).map(line => Number(line.getAttribute("data-line")));

const range = (start: number, end: number) => Array.from({ length: end - start + 1 }, (_, index) => start + index);

const OWNED_LINES = range(12, 30).map(line => `owned ${line}`).join("\n");

const CAUSE = "failed: no such file";

const markName = copy.repeatsAt(copy.repeatPlace(OWNED, 12, 30));

const said = (name: string) => moduleRow(name).getAttribute("aria-label") ?? "";

it("u7685a_a_repeat_is_marked_at_its_lines_and_names_the_other_place", async () => {
  await treeOpen();
  await openFile(NEW);

  await waitFor(() => expect(stamped(NEW)).toEqual(range(6, 22)));
  await screen.findByRole("button", { name: markName });
});

it("u7685b_clicking_the_mark_shows_the_other_place_and_enter_opens_it_in_the_editor", async () => {
  const { app } = await treeOpen();

  await openFile(NEW);
  const place = copy.repeatPlace(OWNED, 12, 30);

  fireEvent.click(await screen.findByRole("button", { name: markName }));
  const shown = within(await screen.findByRole("group", { name: place }));

  await waitFor(() => expect(document.querySelector(".repeat-excerpt")?.textContent).toBe(OWNED_LINES));
  expect(calls(app, "agent.compareFile")).toBeGreaterThan(0);

  const user = userEvent.setup();

  shown.getByRole("button", { name: copy.openRepeat(place) }).focus();
  await user.keyboard("{Enter}");
  await waitFor(() => expect(app.editorCalls).toEqual([{ path: `${WORKTREE.path}/${OWNED}`, line: 12 }]));

  fireEvent.click(screen.getByRole("button", { name: markName }));
  await waitFor(() => expect(screen.queryByRole("group", { name: place })).toBeNull());
});

it("u7685b_a_failed_read_of_the_other_place_says_its_cause_and_the_next_click_reads_again", async () => {
  const { app } = await treeOpen();
  let missing = true;

  app.handlers["agent.compareFile"] = ({ path }) => {
    if (path === OWNED && missing) throw new RpcError(-32603, CAUSE);

    return read(path);
  };

  await openFile(NEW);

  fireEvent.click(await screen.findByRole("button", { name: markName }));
  await screen.findByText(CAUSE, { exact: false });
  fireEvent.click(screen.getByRole("button", { name: markName }));
  await waitFor(() => expect(screen.queryByRole("group", { name: copy.repeatPlace(OWNED, 12, 30) })).toBeNull());
  missing = false;
  fireEvent.click(screen.getByRole("button", { name: markName }));
  await waitFor(() => expect(document.querySelector(".repeat-excerpt")?.textContent).toBe(OWNED_LINES));
});

it("u7685b_a_place_that_is_not_text_says_there_is_no_text_to_show", async () => {
  const { app } = await treeOpen();

  app.handlers["agent.compareFile"] = ({ path }) => path === OWNED ? comparison(path, { status: null, old: { kind: "binary", revision: "b" }, new: { kind: "binary", revision: "b" } }) : read(path);
  await openFile(NEW);
  fireEvent.click(await screen.findByRole("button", { name: markName }));
  await screen.findByText(copy.noTextToShow);
});

it("u7685c_the_row_counts_its_repeats_and_none_says_nothing", async () => {
  await treeOpen(() => found(hit, { source: { kind: "repeats" }, path: NEW, start: 30, end: 32, other: { path: "mod/b.ts", start: 1, end: 3 }, stale: false }, { source: { kind: "repeats" }, path: "mod/b.ts", start: 3, end: 4, other: { path: NEW, start: 6, end: 7 }, stale: false }));

  await waitFor(() => expect(moduleKeys().map(key => key?.slice(2))).toEqual(["mod", "pkg", "tools"]));
  await waitFor(() => expect(said("pkg")).toContain(copy.repeatsCount(2)));
  expect(said("mod")).toContain(copy.repeatsCount(1));
  expect(said("tools")).not.toMatch(/repeat/);
  expect(moduleRow("tools").textContent).not.toMatch(/repeat/);
});

it("u7685d_the_scan_never_delays_a_key", async () => {
  const never = new Promise<ScanSpots>(() => undefined);
  const mounted = await landed(() => ({ files: [counted("a/x.ts", 1, 1), counted("b/x.ts", 1, 1)] }), read);

  mounted.app.handlers["agent.repeatScan"] = () => never;
  await tick();

  press("j");
  await showing("a/x.ts");
});

it("u7685e_scanning_says_so_after_a_moment_and_done_with_none_says_nothing", async () => {
  const slow = deferred<ScanSpots>();
  const mounted = await mountControl(() => ({ files: FILES }), fresh());

  mounted.app.handlers["agent.compareFile"] = ({ path }) => read(path);
  mounted.app.handlers["agent.repeatScan"] = () => slow.promise;
  await openChanges();
  await screen.findByRole("region", { name: copy.changes });
  expect(screen.queryByText(copy.checkingRepeats)).toBeNull();
  await screen.findByText(copy.checkingRepeats);
  expect(calls(mounted.app, "agent.repeatScan")).toBe(1);
  slow.resolve(found());
  await waitFor(() => expect(screen.queryByText(copy.checkingRepeats)).toBeNull());
  expect(screen.queryByText(/repeat/i)).toBeNull();
});

it("u7685e_a_partial_scan_says_so_and_keeps_its_marks", async () => {
  await treeOpen(() => ({ spots: [hit], complete: false }));

  await screen.findByText(copy.repeatsPartial);
  await openFile(NEW);
  await screen.findByRole("button", { name: markName });
});

const status = (kind: Kind) => ({ id: "a", attempt: "1", status_revision: "2", status: { kind, label: kind, since: 0, finished: "1" } });

it("u7685f_a_changed_diff_scans_again_once_and_keeps_the_marks_meanwhile", async () => {
  const second = deferred<ScanSpots>();

  const { app } = await treeOpen(n => n === 2 ? second.promise : found(hit), FILES, ready => {
    ready.handlers["agent.remoteMain"] = () => ({ kind: "moved" });
    ready.handlers["agent.fetchRemoteMain"] = () => ({ commits: 1 });
  });

  const wrote = () => app.emit(event({ name: "agent.toolCall", data: { id: "a", call: { tool: "Edit", arguments: "{}", state: "done", started: 0 } } }));
  const ended = () => app.emit(event({ name: "agent.status", data: status("done") }));


  await openFile(NEW);
  await waitFor(() => expect(stamped(NEW)).toEqual(range(6, 22)));

  ended();
  await tick();
  expect(calls(app, "agent.repeatScan")).toBe(1);
  wrote();
  wrote();
  ended();
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(2));

  expect(stamped(NEW)).toEqual(range(6, 22));
  wrote();
  ended();
  await tick();
  expect(calls(app, "agent.repeatScan")).toBe(2);
  second.resolve(found(hit));
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(3));

  fireEvent.click(await screen.findByRole("button", { name: copy.fetch }));
  await waitFor(() => expect(calls(app, "agent.repeatScan")).toBe(4));
});

it("u7685g_a_mark_is_read_only_and_its_line_takes_a_note_as_any_line_does", async () => {
  await treeOpen();
  await openFile(NEW);
  await waitFor(() => expect(stamped(NEW)).toEqual(range(6, 22)));

  expect([...document.querySelectorAll(".repeat-mark button")].map(button => button.textContent)).toEqual([markName]);

  press("]");
  await saveNote("same as owned");
  expect(screen.getByRole("list", { name: copy.notes }).textContent).toMatch(/line 6/i);
  expect(stamped(NEW)).toEqual(range(6, 22));
});
