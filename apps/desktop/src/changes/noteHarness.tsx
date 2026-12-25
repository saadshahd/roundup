import { fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import type { ConnectedProject } from "../state/connectedProject";
import type { FileComparison } from "@contracts/agent/FileComparison";
import { captureActions } from "../keys/registry";
import { copy } from "./copy";
import { refuseUngroupedRead } from "../testing/fakeApp";
import { mountControl } from "./harness";

export const COMPARISON = { base: "base-commit", oldPath: "src/a.ts", newPath: "src/a.ts", status: "modified", old: { kind: "text", revision: "old-revision", text: "before\nsecond old\n" }, new: { kind: "text", revision: "new-revision", text: "after\nsecond new\n" } } satisfies FileComparison;

export const noteList = () => screen.queryByRole("list", { name: copy.notes });

export const openChanges = async () => {
  const action = await waitFor(() => {
    const found = captureActions(document.body).find(each => each.value === "action:leader:C");

    if (!found) throw new Error("leader.changes is not available");

    return found;
  });

  action.run();
  await screen.findByRole("region", { name: copy.changes });
  await new Promise(resolve => setTimeout(resolve));
};

export const openOverview = async () => {
  const view = await screen.findByRole("region", { name: copy.changes });

  if (!view.contains(document.activeElement)) view.focus();
  fireEvent.keyDown(view, { key: "h" });
  await screen.findByRole("region", { name: copy.overview });
};

const visibleTrees = () => [...document.querySelectorAll<HTMLElement>(".changes-tree")].filter(tree => tree.closest('[aria-hidden="true"], [inert]') === null);

export const take = (row: HTMLElement) => {
  row.focus();
  fireEvent.keyDown(row, { key: " " });
};

export const openFirstModule = async () => take(await waitFor(() => {
  const row = visibleTrees().at(-1)?.querySelector<HTMLElement>('[data-row="module"]');

  if (!row) throw new Error("No module row");

  return row;
}));

export const treeRow = async (path: string): Promise<HTMLElement> => waitFor(() => {
  const list = visibleTrees().at(-1);

  for (const folded of list?.querySelectorAll<HTMLElement>('[data-row="module"][aria-expanded="false"]') ?? []) fireEvent.keyDown(folded, { key: "ArrowRight" });
  const row = [...list?.querySelectorAll<HTMLElement>('[data-row="file"]') ?? []].find(each => each.dataset.path === path);

  if (!row) throw new Error(`No list row for ${path}`);

  return row;
});

let shown = "";

const shownDiff = () => {
  const regions = screen.getAllByRole("region", { name: copy.diff });
  const region = regions.find(each => each.closest<HTMLElement>(".module-file")?.dataset.path === shown) ?? regions[0];

  return region?.querySelector<HTMLElement>(".diff-content") ?? null;
};

export const waitDiff = () => waitFor(() => { if (!shownDiff()) throw new Error("No diff yet"); });

export const openFile = async (path = "src/a.ts") => {
  const row = await treeRow(path);

  shown = path;
  take(row);
  await waitFor(() => { if (!shownDiff()) throw new Error(`${path} is not drawn`); });
  await waitFor(() => { if (document.querySelector('.module-slot[data-pending="true"]')) throw new Error(`${path}'s module is still painting`); });
  await waitDiff();
  await new Promise(resolve => setTimeout(resolve, 50));
};

export const openDiff = async (project = "/p", drafts?: ConnectedProject["drafts"], changed?: Parameters<typeof mountControl>[0]) => {
  const mounted = await mountControl(changed, project, drafts);
  mounted.app.handlers["agent.compareFile"] = params => {
    refuseUngroupedRead(mounted.app, params);

    return { ...COMPARISON, oldPath: params.path, newPath: params.path };
  };

  await openChanges();
  await openFile();

  return mounted;
};

export const startNote = () => {
  const diff = shownDiff()!;

  diff.focus();
  fireEvent.keyDown(diff, { key: "n" });
};

export const beginNote = () => waitFor(() => { if (!screen.queryByRole("form", { name: "Line note" })) startNote(); screen.getByRole("form", { name: "Line note" }); });

export const nextNote = async () => {
  await waitFor(() => { if (screen.queryByRole("form", { name: "Line note" })) throw new Error("The saved note's form is still open"); });
  await beginNote();
};

export const openBatch = async () => {
  const count = await within(await screen.findByRole("region", { name: copy.notesRegion })).findByRole("button", { name: /^\d+ notes?$/ });

  if (!noteList()) {
    fireEvent.click(count);
    await screen.findByRole("list", { name: copy.notes });
  }
};

export const leaveNote = () => fireEvent.keyDown(within(screen.getByRole("form", { name: copy.lineNote })).getByLabelText(copy.note), { key: "Escape" });

export const saveNote = async (text: string) => {
  await waitFor(() => { if (!screen.queryByRole("form", { name: "Line note" })) startNote(); screen.getByRole("form", { name: "Line note" }); });
  const form = within(screen.getByRole("form", { name: "Line note" }));
  fireEvent.input(form.getByLabelText("Note"), { target: { value: text } });
  fireEvent.click(form.getByRole("button", { name: "Save" }));
  await openBatch();
  await waitFor(() => { if (screen.queryByRole("textbox", { name: "Note" })) throw new Error("Note persistence is pending"); });
};
