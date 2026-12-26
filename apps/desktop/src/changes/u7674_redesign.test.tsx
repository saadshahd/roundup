import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { copy } from "./copy";
import { COMPARISON, openChanges, openFirstModule, take, treeRow, startNote, waitDiff } from "./noteHarness";
import { mountControl, WORKTREE } from "./harness";
import type { ChangedFile } from "@contracts/agent/ChangedFile";

class IdleObserver { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }

beforeEach(() => { vi.stubGlobal("IntersectionObserver", IdleObserver); });

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

const FIRST = "src/a.ts";

const FILES = { files: [
  { path: "z.ts", status: "modified" as const, line: 1, counts: { added: 4, removed: 1 }, blob: null },
  { path: "src/a.ts", status: "modified" as const, line: 12, counts: { added: 12, removed: 3 }, blob: null },
  { path: "src/b.ts", status: "added" as const, line: 1, counts: null, blob: null },
] };

const open = async (changed: () => { files: ChangedFile[] } = () => FILES) => {
  const mounted = await mountControl(changed);

  mounted.app.handlers["agent.compareFile"] = ({ path }) => ({ ...COMPARISON, oldPath: path, newPath: path });
  await openChanges();
  await openFirstModule();
  await screen.findByRole("region", { name: "Changes" });

  return mounted;
};

const showing = (path: string) => waitFor(() => expect([...document.querySelectorAll<HTMLElement>(".module-file")].map(each => each.dataset.path)).toContain(path));

const absent = (query: () => HTMLElement | null) => expect(query()).toBeNull();

// SAFETY: every agent.compareFile call carries a `path`.
const compared = (app: Awaited<ReturnType<typeof open>>["app"]) => app.calls.filter(call => call.method === "agent.compareFile").map(call => (call.params as { path: string }).path);

it("u7674a_the_tree_stays_while_a_file_is_open", async () => {
  await open();
  await showing("src/a.ts");

  absent(() => screen.queryByRole("button", { name: /^Back/ }));
  expect(document.querySelector(".changes-tree")).toBeTruthy();
});

it("u7674a_a_group_switcher_shows_only_with_several_groups", async () => {
  const { app, connected } = await open();

  absent(() => screen.queryByRole("list", { name: "Repositories and branches" }));
  app.handlers["agent.ownedChanges"] = () => ({ groups: [
    { repo: WORKTREE.path, checkout: WORKTREE.path, branch: "one", base: "main", base_commit: "1111111", files: FILES.files },
    { repo: "/p/other", checkout: "/p/other", branch: "two", base: "main", base_commit: "1111111", files: [{ path: "o.ts", status: "modified", line: 1, counts: { added: 7, removed: 0 }, blob: null }] },
  ] });
  await connected.owned.refresh("a");
  await screen.findByRole("list", { name: "Repositories and branches" });
});

it("u8333a_the_view_shows_no_bar_name_base_picker_count_or_progress", async () => {
  await open();
  await showing("src/a.ts");

  const view = await screen.findByRole("region", { name: "Changes" });

  expect(view.textContent).not.toMatch(/From /);
  expect(within(view).queryByRole("button", { name: copy.overview })).toBeNull();
});

it("u8333a_the_close_button_closes_the_view", async () => {
  await open();
  fireEvent.click(await screen.findByRole("button", { name: copy.closeChanges }));
  await waitFor(() => absent(() => screen.queryByRole("region", { name: "Changes" })));
});

it("u7674b_escape_closes_the_view_unless_a_note_field_holds_it", async () => {
  await open();
  await showing("src/a.ts");
  await waitDiff();
  startNote();
  fireEvent.keyDown(await screen.findByLabelText("Note"), { key: "Escape" });
  screen.getByLabelText("Diff");
  fireEvent.keyDown(screen.getByRole("region", { name: "Changes" }), { key: "Escape" });
  await waitFor(() => absent(() => screen.queryByRole("region", { name: "Changes" })));
});

it("u7674c_file_rows_show_counts", async () => {
  await open();

  const a = await treeRow("src/a.ts");
  const b = await treeRow("src/b.ts");

  await waitFor(() => expect(a.textContent).toMatch(/12.*3/));
  expect(b.textContent).not.toMatch(/\d/);
});

it("u7674e_up_and_down_never_blank_the_pane", async () => {
  const { app } = await open(() => ({ files: [...FILES.files, { path: "zeta/m.rs", status: "modified" as const, line: 1, counts: null, blob: null }] }));

  await showing("src/a.ts");
  let release: () => void = () => {};

  app.handlers["agent.compareFile"] = async ({ path }) => { await new Promise<void>(resolve => { release = resolve; });

    return { ...COMPARISON, oldPath: path, newPath: path }; };

  const zeta = document.querySelector<HTMLElement>('[data-key="m:zeta"]');

  if (!zeta) throw new Error("No zeta row");
  take(zeta);
  await waitFor(() => expect(compared(app)).toContain("zeta/m.rs"));
  await showing(FIRST);
  release();
  await showing("zeta/m.rs");
});
