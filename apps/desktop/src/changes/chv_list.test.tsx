import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { expect, it, vi } from "vitest";
import type { FileComparison } from "@contracts/agent/FileComparison";
import type { Spot } from "@contracts/agent/Spot";
import { rowOf } from "../rail/railFixture";
import { copy } from "./copy";
import { mountControl } from "./harness";
import { openChanges, take } from "./noteHarness";
import { MODS, absent, at, calls, closeButton, comparison, content, counted, drawn, edited, file, fileRows, fresh, gone, isOpen, landed, marks, moduleKeys, moduleRow, mountRailWith, multi, open, openPaths, owning, press, region, scrolled, scrolledTo, scroller, section, setUpView, showing, slot, there, treeFocus, written } from "./viewHarness";

setUpView();


const FILES = [
  counted("crates/a/src/x.rs", 5, 1),
  counted("crates/a/src/w.rs", 3, 2),
  counted("crates/b/src/y.rs", 7, 4),
  counted("crates/c/tests/z.rs", 2, 2),
  counted("pnpm-lock.yaml", 40, 30),
  counted("crates/a/generated/g.rs", 9, 9),
  counted("crates/b/generated/h.rs", 1, 9),
];

const quiet = (kind: string) => there(region().querySelector<HTMLElement>(`[data-key="k:${kind}"]`));

const unfolded = (kind: string) => quiet(kind).getAttribute("aria-expanded");

const finder = () => screen.getByRole<HTMLInputElement>("textbox", { name: copy.findFile });

const typeIn = (letters: string) => fireEvent.input(finder(), { target: { value: letters } });

const find = async (letters: string, rows: string[]) => {
  press("/");
  typeIn(letters);
  await waitFor(() => expect(fileRows()).toEqual(rows));
};

it("chv1_a_module_of_one_file_is_one_row_and_a_name_two_rows_share_shows_its_folder", async () => {
  await landed(() => ({ files: [...FILES, counted("scenarios/s.md", 1, 0), counted("crates/a/scenarios/t.md", 1, 0), counted("crates/a/scenarios/u.md", 1, 0), counted("scenarios/v.md", 1, 0)] }));

  expect(moduleRow("crates/b").dataset.row).toBe("file");
  within(moduleRow("crates/b")).getByText("y.rs");
  within(moduleRow("scenarios")).getByText("scenarios");
  within(moduleRow("crates/a/scenarios")).getByText((_text, element) => element?.className === "path-words" && element.textContent === "a/scenarios");
  within(moduleRow("crates/a")).getByText("a");
});

it("chv2_generated_files_start_folded_and_a_click_or_a_key_unfolds_and_folds_them", async () => {
  await landed(() => ({ files: FILES }));
  expect(moduleRow("crates/a").getAttribute("aria-expanded")).toBe("true");
  expect(unfolded("generated")).toBe("false");
  expect(quiet("generated").textContent).toBe(`${copy.generated}2${copy.addedLines(10)}${copy.removedLines(18)}`);

  for (const want of ["true", "false"]) {
    fireEvent.click(quiet("generated"));
    await waitFor(() => expect(unfolded("generated")).toBe(want));
  }

  quiet("generated").focus();

  for (const [key, want] of [["ArrowRight", "true"], ["ArrowLeft", "false"], ["Enter", "true"], ["Enter", "false"]] as const) {
    press(key, quiet("generated"));
    await waitFor(() => expect(unfolded("generated")).toBe(want));
  }
});

it("chv2_an_unfolded_group_stays_unfolded_when_the_list_changes", async () => {
  let files = FILES;
  const { connected } = await landed(() => ({ files }));

  fireEvent.click(quiet("generated"));
  fireEvent.click(moduleRow("crates/a"));
  await waitFor(() => expect(moduleRow("crates/a").getAttribute("aria-expanded")).toBe("false"));
  files = [...FILES, counted("crates/d/src/new.rs", 1, 0)];
  await connected.owned.refresh("a");
  await waitFor(() => expect(moduleKeys()).toContain("m:crates/d"));
  expect(unfolded("generated")).toBe("true");
  expect(moduleRow("crates/a").getAttribute("aria-expanded")).toBe("false");
});

it("chv2_above_60_files_only_the_open_group_starts_unfolded", async () => {
  await landed(() => ({ files: ["a", "b"].flatMap(name => Array.from({ length: 31 }, (_, index) => file(`${name}/f${index}.ts`))) }));
  await showing("a/f0.ts");
  expect([moduleRow("a"), moduleRow("b")].map(row => row.getAttribute("aria-expanded"))).toEqual(["true", "false"]);
  take(moduleRow("b"));
  await showing("b/f0.ts");
  await waitFor(() => expect(moduleRow("b").getAttribute("aria-expanded")).toBe("true"));
  expect(moduleRow("a").getAttribute("aria-expanded")).toBe("true");
});

it("chv2_a_deleted_file_opens_its_lines_only_when_its_row_is_chosen", async () => {
  await landed(() => ({ files: [counted("a/x.ts", 1, 1), ...["old/b.ts", "old/c.ts"].map(path => ({ ...counted(path, 0, 9), status: "deleted" as const }))] }));
  fireEvent.click(quiet("deleted"));
  await showing("old/b.ts");
  const title = (path: string) => there(section(path)?.querySelector(".file-line")).getAttribute("aria-expanded");

  expect([title("old/b.ts"), title("old/c.ts")]).toEqual(["false", "false"]);
  fireEvent.click(there(region().querySelector('[data-row="file"][data-path="old/c.ts"]')));
  await waitFor(() => expect(title("old/c.ts")).toBe("true"));
  expect(title("old/b.ts")).toBe("false");
});

it("chv4_j_and_k_step_files_take_a_folded_group_as_one_stop_and_wrap", async () => {
  await landed(() => ({ files: FILES }));
  await waitFor(() => expect(treeFocus()).toBe("crates/a/src/w.rs"));
  const walked: (string | undefined)[] = [];

  for (let count = 0; count < 6; count += 1) { press("j"); walked.push(treeFocus()); }

  expect(walked).toEqual(["crates/a/src/x.rs", "m:crates/b", "crates/c/tests/z.rs", "k:generated", "k:lockfile", "crates/a/src/w.rs"]);
  press("k");
  expect(treeFocus()).toBe("k:lockfile");
});

it("chv6_a_refused_file_is_asked_for_once_and_a_slow_git_again", async () => {
  const refuse = (path: string): FileComparison => { throw new Error(path === "m/a.ts" ? "too_large: 5 MiB" : "worktree_failed: Git deadline exceeded"); };

  const { app } = await landed(() => ({ files: [file("m/a.ts"), file("n/b.ts")] }), refuse);
  const asked = (path: string) => app.calls.filter(call => call.method === "agent.compareFile" && JSON.stringify(call.params).includes(path)).length;

  await within(there(section("m/a.ts"))).findByText("Too large to show here.");
  absent(() => within(there(section("m/a.ts"))).queryByRole("button", { name: copy.retry }));
  take(moduleRow("n"));
  await waitFor(() => expect(asked("n/b.ts")).toBeGreaterThan(1), { timeout: 3000 });
  expect(asked("m/a.ts")).toBe(1);
});

it("chv7_a_failed_list_keeps_the_last_one_and_says_why_in_place_of_the_totals", async () => {
  let fails = false;

  const { connected } = await landed(() => { if (fails) throw new Error("worktree_failed: Git deadline exceeded");

 return { files: FILES }; });

  const head = () => there(region().querySelector<HTMLElement>(".changes-head"));

  await showing("crates/a/src/x.rs");
  fails = true;
  void connected.owned.refresh("a");
  await within(head()).findByText("git took too long to answer.", undefined, { timeout: 12_000 });
  isOpen("crates/a/src/x.rs");
  absent(() => head().querySelector(".change-counts"));
  expect(moduleKeys()).toContain("m:crates/b");
  fails = false;
  fireEvent.click(within(head()).getByRole("button", { name: copy.retry }));
  await waitFor(() => expect(head().textContent).toContain(copy.filesCount(FILES.length)));
}, 20_000);

it("chv8_rows_past_the_first_screen_wait_for_the_first_code", async () => {
  let answer = (_value: FileComparison) => {};

  const pending = new Promise<FileComparison>(resolve => { answer = resolve; });

  await landed(() => ({ files: Array.from({ length: 120 }, (_, index) => file(`m${String(index).padStart(3, "0")}/x.ts`)) }), path => path === "m000/x.ts" ? pending : comparison(path));
  await screen.findByText(copy.loadingFile("m000/x.ts"));
  expect(moduleKeys().length).toBeLessThan(60);
  answer(comparison("m000/x.ts"));
  await waitFor(() => expect(moduleKeys()).toHaveLength(120));
});

it("u7679c_when_the_open_item_leaves_focus_moves_to_its_neighbour", async () => {
  let list = MODS;
  const { connected } = await open(() => ({ files: list }));

  await showing("a/x.ts");
  list = MODS.slice(1);
  await connected.owned.refresh("a");
  await screen.findByText(copy.fileGone("a", copy.remoteMain));
  await showing("b/x.ts");
  await waitFor(() => expect(treeFocus()).toBe("m:b"));
  list = [];
  await connected.owned.refresh("a");
  await screen.findByText(copy.noChangesLeft);
  await waitFor(() => expect(region().contains(document.activeElement)).toBe(true));
  press("Escape", there(document.activeElement));
  await gone(() => screen.queryByRole("region", { name: copy.changes }));
});

it("u7679c_reopening_restores_the_open_item_its_scroll_and_line", async () => {
  let list = MODS;
  const { app } = await mountRailWith(id => owning(id === "a" ? list : [file("other.ts")]));
  const icon = () => within(rowOf("a")).findByRole("button", { name: copy.changedFiles(list.length) });
  const opener = await icon();

  fireEvent.click(opener);
  await showing("a/x.ts");
  take(await waitFor(() => moduleRow("b")));
  await showing("b/x.ts");
  await drawn("b/x.ts");
  press("]");
  press("]");
  await marks(at("new", 21));
  scrolled();
  const kept = scrolledTo(scroller());

  fireEvent.click(closeButton());
  await gone(() => screen.queryByRole("region", { name: copy.changes }));
  await waitFor(() => expect(document.activeElement).toBe(opener));
  fireEvent.click(opener);
  await showing("b/x.ts");
  await marks(at("new", 21));
  expect(written(scroller())[0]).toBe(kept);
  await waitFor(() => expect(treeFocus()).toBe("m:b"));

  fireEvent.click(closeButton());
  await gone(() => screen.queryByRole("region", { name: copy.changes }));
  list = [file("a/x.ts"), file("c/x.ts")];
  edited(app, "a");
  fireEvent.click(await icon());
  await showing("a/x.ts");
});

it("cvf1a_the_view_opens_on_the_first_item_and_reads_no_other", async () => {
  const { app } = await landed(() => ({ files: MODS }));

  await showing("a/x.ts");
  await waitFor(() => expect(treeFocus()).toBe("m:a"));
  expect(calls(app, "agent.compareFile")).toBeGreaterThan(0);
  expect(JSON.stringify(app.calls.filter(call => call.method === "agent.compareFile"))).not.toContain("b/x.ts");
});

it("u7679d_escape_clears_the_find_before_it_closes_the_view", async () => {
  await landed(() => ({ files: FILES }));
  take(moduleRow("crates/b"));
  await showing("crates/b/src/y.rs");
  await find("tests", ["crates/c/tests/z.rs"]);
  press("?");
  await screen.findByRole("region", { name: copy.keys });
  press("Escape");
  await gone(() => screen.queryByRole("region", { name: copy.keys }));
  expect(finder().value).toBe("tests");
  press("Escape");
  await gone(() => screen.queryByRole("textbox", { name: copy.findFile }));
  await waitFor(() => expect(treeFocus()).toBe("m:crates/b"));
  press("Escape");
  await gone(() => screen.queryByRole("region", { name: copy.changes }));
});

it("u7679d_slash_opens_the_find_and_a_letter_pressed_in_the_list_opens_nothing", async () => {
  await landed(() => ({ files: FILES }));
  take(moduleRow("crates/b"));
  await drawn("crates/b/src/y.rs");
  press("x", moduleRow("crates/b"));
  absent(() => screen.queryByRole("textbox", { name: copy.findFile }));
  press("/", moduleRow("crates/b"));
  await waitFor(() => expect(document.activeElement).toBe(finder()));
  press("Escape", finder());
  await gone(() => screen.queryByRole("textbox", { name: copy.findFile }));
  press("/", there(content("crates/b/src/y.rs")));
  await waitFor(() => expect(document.activeElement).toBe(finder()));
});

it("u7679d_typed_letters_narrow_the_list_and_unfold_what_matches", async () => {
  await landed(() => ({ files: FILES }));
  await find("X.RS", ["crates/a/src/x.rs"]);
  typeIn("generated");
  await waitFor(() => expect(fileRows()).toEqual(["crates/a/generated/g.rs", "crates/b/generated/h.rs"]));
  typeIn("zzz");
  await screen.findByText(copy.noFileMatches("zzz"));
  expect(region().querySelectorAll(".changes-tree [data-row]")).toHaveLength(0);
});

it("u7679d_enter_opens_the_first_match_and_down_moves_into_the_list", async () => {
  await landed(() => ({ files: FILES }));
  await find("generated", ["crates/a/generated/g.rs", "crates/b/generated/h.rs"]);
  press("ArrowDown", finder());
  await waitFor(() => expect(treeFocus()).toBe("k:generated"));
  finder().focus();
  press("Enter", finder());
  await showing("crates/a/generated/g.rs");
  await waitFor(() => expect(treeFocus()).toBe("crates/a/generated/g.rs"));
  expect(finder().value).toBe("generated");
});

it("u7679d_finding_fires_no_key_reads_no_file_and_leaves_the_open_scroll_alone", async () => {
  const { app } = await landed(() => ({ files: FILES }), path => multi(path));

  take(moduleRow("crates/b"));
  await drawn("crates/b/src/y.rs");
  const [scroll, reads, writes] = [slot(), calls(app, "agent.compareFile"), written(scroller()).length];

  press("/");
  await waitFor(() => expect(document.activeElement).toBe(finder()));

  for (const key of ["j", "k", "v", "x", "r", "g", "n", "/", "]", "[", "?", "e", "Delete"]) press(key, finder());
  typeIn("tests");
  await waitFor(() => expect(fileRows()).toEqual(["crates/c/tests/z.rs"]));
  absent(() => screen.queryByRole("form", { name: copy.lineNote }));
  absent(() => screen.queryByRole("region", { name: copy.keys }));
  expect(slot()).toBe(scroll);
  expect(openPaths()).toEqual(["crates/b/src/y.rs"]);
  expect(calls(app, "agent.compareFile")).toBe(reads);
  expect(written(scroller()).length).toBe(writes);
});

it("u7679d_enter_in_the_find_opens_the_only_file_of_a_module_and_focuses_its_row", async () => {
  await landed(() => ({ files: FILES }));
  press("/");
  typeIn("y.rs");
  await waitFor(() => expect(moduleKeys()).toEqual(["m:crates/b"]));
  press("Enter", finder());
  await showing("crates/b/src/y.rs");
  await waitFor(() => expect(treeFocus()).toBe("m:crates/b"));
});

it("u7679d_a_closed_view_forgets_the_find", async () => {
  await landed(() => ({ files: FILES }));
  await find("tests", ["crates/c/tests/z.rs"]);
  fireEvent.click(closeButton());
  await gone(() => screen.queryByRole("region", { name: copy.changes }));
  await openChanges();
  absent(() => screen.queryByRole("textbox", { name: copy.findFile }));
  expect(moduleKeys()).toContain("m:crates/a");
});

const REPEAT: Spot = { source: { kind: "repeats" }, path: "crates/a/src/x.rs", start: 1, end: 3, other: { path: "crates/c/tests/z.rs", start: 1, end: 3 }, stale: false };

it("u8034_a_rows_mark_is_one_control_whose_tooltip_and_name_say_its_most_urgent_signal", async () => {
  const mounted = await mountControl(() => ({ files: FILES }), fresh());

  mounted.app.handlers["agent.compareFile"] = ({ path }) => comparison(path);
  mounted.app.handlers["agent.repeatScan"] = () => ({ spots: [REPEAT, { ...REPEAT, start: 5, end: 7 }], complete: true });
  await openChanges();
  const mark = await within(await waitFor(() => moduleRow("crates/a"))).findByRole("button", { name: copy.repeatsCount(2) });

  expect(moduleRow("crates/a").getAttribute("aria-label")).toContain(copy.repeatsCount(2));
  expect(moduleRow("crates/a").querySelectorAll("button")).toHaveLength(1);
  vi.spyOn(mark, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, 20));
  fireEvent.pointerEnter(mark, { pointerType: "mouse", clientX: 10, clientY: 10 });
  expect((await screen.findByRole("tooltip")).textContent).toBe(copy.repeatsCount(2));
});
