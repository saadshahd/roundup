import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import type { Filed } from "@contracts/feedback/Filed";
import type { Draft } from "@contracts/feedback/Draft";
import { afterEach, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { DrawerHost } from "../drawer/DrawerHost";
import { takeRequest } from "../feedbackRequest";
import { Rail } from "../rail/Rail";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { agent } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { Feedback } from "./Feedback";

const ISSUE = "https://github.com/saadshahd/roundup/issues/7300";

const call = (time: number, error: string) => ({ time, agent: "alpha", error, input: `{"q":"${error}"}` });

const note = (time: number, text: string) => ({ time, agent: "alpha", text });

const base = (id: string, text: string, calls: Draft["calls"], notes: Draft["notes"] = []): Draft => ({ id, text, tool: "rup", calls, notes });

const seeded = (): Draft[] => [
  base("d1", "older report", [call(1000, "boom")]),
  base("d2", "newer report", [call(5000, "bang"), call(6000, "crash")], [note(5500, "seen twice")]),
  base("d3", "third report", [call(3000, "thud")]),
];

afterEach(() => {
  vi.useRealTimers();
  cleanup();
  takeRequest();
});

const mount = async (drafts: Draft[] = seeded()) => {
  const app = createFakeApp();
  const live = new Map(drafts.map(draft => [draft.id, draft]));
  const dropped = new Set<string>();
  const sends: unknown[] = [];
  const discarded: unknown[] = [];
  let filed: () => Promise<Filed> = async () => ({ number: 7300, url: ISSUE });

  const visible = () => [...live.values()].filter(draft => !dropped.has(draft.id));

  app.handlers["rail.tree"] = () => [{ ...agent("a", "working", "go", { name: "alpha" }), feedback_drafts: visible().length }];
  app.handlers["terminal.list"] = () => [];
  app.handlers["pad.list"] = () => [];
  app.handlers["machine.list"] = () => ({ machines: [], version: "0.1.21" });
  app.handlers["feedback.check"] = () => ({ gh: "ready", diagnostics: "" });
  app.handlers["feedback.drafts"] = () => visible();
  app.handlers["feedback.draftGet"] = (params) => live.get((params as { draft: string }).draft) ?? null;
  app.handlers["feedback.draftDrop"] = (params) => { dropped.add((params as { draft: string }).draft); return null; };
  app.handlers["feedback.draftRestore"] = (params) => { dropped.delete((params as { draft: string }).draft); return null; };
  app.handlers["feedback.draftDiscard"] = (params) => { discarded.push(params); return null; };
  app.handlers["feedback.draftMerge"] = (params) => {
    const ids = (params as { drafts: string[] }).drafts;
    const parts = ids.map(id => live.get(id)!);
    const merged = base("m1", parts.map(part => part.text).join("\n"), parts.flatMap(part => part.calls), parts.flatMap(part => part.notes));

    for (const id of ids) live.delete(id);
    live.set(merged.id, merged);

    return merged;
  };
  app.handlers["feedback.send"] = (params) => { sends.push(params); return filed(); };
  app.feedbackFacts = async () => ({ version: "1.2.3", commit: "abc", macos: "15.1" });
  app.claudeBinary = async () => null;
  app.opencodeBinary = async () => null;

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  render(() => <ToastHost><ConnectedProjectContext value={connected}>
    <Rail />
    <DrawerHost drawer={connected.drawer} reducedMotion={() => false} />
    <Feedback notify={() => {}} />
  </ConnectedProjectContext></ToastHost>);
  await connected.rail.settled();

  return { app, sends, discarded, answer: (next: () => Promise<Filed>) => { filed = next; } };
};

const openPane = async () => {
  fireEvent.click(await screen.findByRole("button", { name: "3 reports drafted" }));

  return await waitFor(() => {
    const pane = document.querySelector<HTMLElement>(".reports-pane");

    if (!pane || pane.querySelectorAll(".reports-row").length === 0) throw new Error("pane not listed");

    return pane;
  });
};

const rowsOf = (pane: HTMLElement) => [...pane.querySelectorAll<HTMLElement>(".reports-row")];

const openDraft = async (pane: HTMLElement, text: string) => {
  const row = rowsOf(pane).find(each => each.textContent?.includes(text))!;

  fireEvent.click(within(row).getByRole("button", { name: "Open" }));
  await waitFor(() => expect(pane.querySelector("textarea")).not.toBeNull());
};

it("af14_selecting_the_mark_lists_the_drafts_and_one_opens_with_calls_and_notes", async () => {
  await mount();

  const pane = await openPane();

  expect(rowsOf(pane).map(row => row.querySelector(".reports-first")?.textContent)).toEqual(["newer report", "third report", "older report"]);
  expect(rowsOf(pane)[0]?.textContent).toContain("2 calls");
  expect(rowsOf(pane)[0]?.textContent).toContain("1 note");
  await openDraft(pane, "newer report");
  expect(pane.querySelector("textarea")?.value).toBe("newer report");
  expect(pane.querySelectorAll(".reports-call").length).toBe(2);
  expect(pane.textContent).toContain("bang");
  expect(pane.textContent).toContain('{"q":"crash"}');
  expect(pane.textContent).toContain("seen twice");
});

it("af14_send_opens_the_dialog_with_the_draft_and_a_failed_send_keeps_it", async () => {
  const { sends, discarded, answer } = await mount();
  const pane = await openPane();

  await openDraft(pane, "newer report");
  fireEvent.input(pane.querySelector("textarea")!, { target: { value: "newer report, edited" } });
  fireEvent.click(within(pane).getByRole("button", { name: "Send" }));

  const field = await waitFor(() => {
    const found = document.querySelector<HTMLTextAreaElement>(".feedback-form textarea");

    if (!found || found.value === "") throw new Error("dialog not filled");

    return found;
  });

  expect(field.value).toBe("newer report, edited");
  expect(document.querySelector(".feedback-form")?.textContent).toContain("roundup 1.2.3");
  answer(async () => { throw new RpcError(-32002, "gh: HTTP 401: Bad credentials"); });
  fireEvent.click(within(document.querySelector<HTMLElement>(".feedback-form")!).getByRole("button", { name: "Send" }));
  await waitFor(() => expect(sends).toHaveLength(1));
  const submit = () => within(document.querySelector<HTMLElement>(".feedback-form")!).getByRole("button", { name: "Send" });

  await waitFor(() => expect(submit().getAttribute("aria-disabled")).not.toBe("true"));
  expect(discarded).toEqual([]);
  answer(async () => ({ number: 7300, url: ISSUE }));
  fireEvent.click(submit());
  await waitFor(() => expect(discarded).toEqual([{ draft: "d2" }]));
});

it("af14_drop_removes_and_undo_restores_with_calls_and_notes", async () => {
  const { app } = await mount();
  const pane = await openPane();

  await openDraft(pane, "newer report");
  fireEvent.click(within(pane).getByRole("button", { name: "Drop" }));
  await waitFor(() => expect(rowsOf(pane).map(row => row.textContent).join()).not.toContain("newer report"));
  expect(app.calls.filter(each => each.method === "feedback.draftDrop").map(each => each.params)).toEqual([{ draft: "d2" }]);
  fireEvent.click(await within(pane).findByRole("button", { name: "Undo" }));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(3));
  expect(app.calls.filter(each => each.method === "feedback.draftRestore").map(each => each.params)).toEqual([{ draft: "d2" }]);
  expect(rowsOf(pane)[0]?.textContent).toContain("2 calls");
  expect(rowsOf(pane)[0]?.textContent).toContain("1 note");
});

it("af14_a_drop_is_final_after_the_undo_window", async () => {
  await mount();

  const pane = await openPane();

  await openDraft(pane, "older report");
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  fireEvent.click(within(pane).getByRole("button", { name: "Drop" }));
  await within(pane).findByRole("button", { name: "Undo" });
  vi.advanceTimersByTime(7900);
  expect(within(pane).queryByRole("button", { name: "Undo" })).not.toBeNull();
  vi.advanceTimersByTime(200);
  await waitFor(() => expect(within(pane).queryByRole("button", { name: "Undo" })).toBeNull());
  expect(rowsOf(pane)).toHaveLength(2);
});

it("af14_merge_keeps_every_call_and_note_once", async () => {
  const { app } = await mount();
  const pane = await openPane();

  expect(within(pane).queryByRole("button", { name: "Merge" })).toBeNull();
  fireEvent.click(within(rowsOf(pane)[0]!).getByRole("checkbox"));
  expect(within(pane).queryByRole("button", { name: "Merge" })).toBeNull();
  fireEvent.click(within(rowsOf(pane)[2]!).getByRole("checkbox"));
  fireEvent.click(within(pane).getByRole("button", { name: "Merge" }));
  await waitFor(() => expect(pane.querySelectorAll(".reports-call").length).toBe(3));
  expect(app.calls.filter(each => each.method === "feedback.draftMerge").map(each => each.params)).toEqual([{ drafts: ["d2", "d1"] }]);
  expect(pane.querySelectorAll(".reports-note").length).toBe(1);
  expect(pane.textContent).toContain("boom");
  expect(pane.textContent).toContain("bang");
  expect(pane.textContent).toContain("crash");
});
