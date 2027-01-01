import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import type { Filed } from "@contracts/feedback/Filed";
import type { Draft } from "@contracts/feedback/Draft";
import type { DraftId } from "@contracts/feedback/DraftId";
import type { DraftMerge } from "@contracts/feedback/DraftMerge";
import { afterEach, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { DrawerHost } from "../drawer/DrawerHost";
import { takeRequest } from "../feedbackRequest";
import { Rail } from "../rail/Rail";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { agent } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { Feedback } from "../feedback/Feedback";
import { draftText } from "../feedback/facts";
import { copy as reportsCopy } from "./copy";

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
  app.handlers["feedback.draftGet"] = (params: DraftId) => live.get(params.draft) ?? null;
  app.handlers["feedback.draftDrop"] = (params: DraftId) => {
    dropped.add(params.draft);

    return null;
  };

  app.handlers["feedback.draftRestore"] = (params: DraftId) => {
    dropped.delete(params.draft);

    return null;
  };

  app.handlers["feedback.draftDiscard"] = (params: DraftId) => {
    discarded.push(params);

    return null;
  };

  app.handlers["feedback.draftMerge"] = (params: DraftMerge) => {
    const ids = params.drafts;
    const parts = ids.flatMap(id => live.get(id) ?? []);
    const merged = base("m1", parts.map(part => part.text).join("\n"), parts.flatMap(part => part.calls), parts.flatMap(part => part.notes));

    for (const id of ids) live.delete(id);
    live.set(merged.id, merged);

    return merged;
  };

  app.handlers["feedback.send"] = (params) => {
    sends.push(params);

    return filed();
  };

  app.feedbackFacts = async () => ({ version: "1.2.3", commit: "abc", macos: "15.1" });
  app.claudeBinary = async () => null;
  app.opencodeBinary = async () => null;

  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

  render(() => <ToastHost><ConnectedProjectContext value={connected}>
    <Rail />
    <DrawerHost drawer={connected.drawer} reducedMotion={() => false} />
    <Feedback notify={() => {}} app={app} connection={() => connected} project={() => "/p"} />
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

const says = (scope: Element | null | undefined, text: string) => (scope?.textContent ?? "").includes(text);

const buttonOf = (scope: HTMLElement, name: string) => within(scope).queryByRole("button", { name });

const sendOf = () => {
  const form = document.querySelector<HTMLElement>(".feedback-form");

  if (!form) throw new Error("no dialog");

  return within(form).getByRole("button", { name: "Send" });
};

const rowsOf = (pane: HTMLElement) => [...pane.querySelectorAll<HTMLElement>(".reports-row")];

const textareaOf = (pane: HTMLElement) => {
  const field = pane.querySelector("textarea");

  if (!field) throw new Error("no textarea");

  return field;
};

const openDraft = async (pane: HTMLElement, text: string) => {
  const row = rowsOf(pane).find(each => says(each, text));

  if (!row) throw new Error(`no row ${text}`);

  fireEvent.click(within(row).getByRole("button", { name: "Open" }));
  await waitFor(() => expect(pane.querySelector("textarea")).not.toBeNull());
};

it("af14_selecting_the_mark_lists_the_drafts_and_one_opens_with_calls_and_notes", async () => {
  await mount();

  const pane = await openPane();

  expect(rowsOf(pane).map(row => row.querySelector(".reports-first")?.textContent)).toEqual(["newer report", "third report", "older report"]);
  expect(says(rowsOf(pane)[0], "2 calls")).toBe(true);
  expect(says(rowsOf(pane)[0], "1 note")).toBe(true);
  await openDraft(pane, "newer report");
  expect(pane.querySelector("textarea")?.value).toBe("newer report");
  expect(pane.querySelectorAll(".reports-call").length).toBe(2);
  expect(says(pane, "bang")).toBe(true);
  expect(says(pane, '{"q":"crash"}')).toBe(true);
  expect(says(pane, "seen twice")).toBe(true);
});

it("af14_send_opens_the_dialog_with_the_draft_and_a_failed_send_keeps_it", async () => {
  const { sends, discarded, answer } = await mount();
  const pane = await openPane();

  await openDraft(pane, "newer report");
  fireEvent.input(textareaOf(pane), { target: { value: "newer report, edited" } });
  fireEvent.click(within(pane).getByRole("button", { name: "Send" }));

  const field = await waitFor(() => {
    const found = document.querySelector<HTMLTextAreaElement>(".feedback-form textarea");

    if (!found || found.value === "") throw new Error("dialog not filled");

    return found;
  });

  expect(field.value).toBe("newer report, edited");
  expect(says(document.querySelector(".feedback-form"), "roundup 1.2.3")).toBe(true);
  answer(async () => { throw new RpcError(-32002, "gh: HTTP 401: Bad credentials"); });
  fireEvent.click(sendOf());
  await waitFor(() => expect(sends).toHaveLength(1));

  await waitFor(() => expect(sendOf().getAttribute("aria-disabled")).not.toBe("true"));
  expect(discarded).toEqual([]);
  answer(async () => ({ number: 7300, url: ISSUE }));
  fireEvent.click(sendOf());
  await waitFor(() => expect(discarded).toEqual([{ draft: "d2" }]));
});

it("af14_drop_removes_and_undo_restores_with_calls_and_notes", async () => {
  const { app } = await mount();
  const pane = await openPane();

  await openDraft(pane, "newer report");
  fireEvent.click(within(pane).getByRole("button", { name: "Drop" }));
  await waitFor(() => expect(rowsOf(pane).some(row => says(row, "newer report"))).toBe(false));
  expect(app.calls.filter(each => each.method === "feedback.draftDrop").map(each => each.params)).toEqual([{ draft: "d2" }]);
  fireEvent.click(await within(pane).findByRole("button", { name: "Undo" }));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(3));
  expect(app.calls.filter(each => each.method === "feedback.draftRestore").map(each => each.params)).toEqual([{ draft: "d2" }]);
  expect(says(rowsOf(pane)[0], "2 calls")).toBe(true);
  expect(says(rowsOf(pane)[0], "1 note")).toBe(true);
});

it("af14_a_drop_is_final_after_the_undo_window", async () => {
  await mount();

  const pane = await openPane();

  await openDraft(pane, "older report");
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  fireEvent.click(within(pane).getByRole("button", { name: "Drop" }));
  await within(pane).findByRole("button", { name: "Undo" });
  vi.advanceTimersByTime(7900);
  expect(buttonOf(pane, "Undo")).not.toBeNull();
  vi.advanceTimersByTime(200);
  await waitFor(() => expect(buttonOf(pane, "Undo")).toBeNull());
  expect(rowsOf(pane)).toHaveLength(2);
});

it("af14_merge_keeps_every_call_and_note_once", async () => {
  const { app } = await mount();
  const pane = await openPane();

  expect(buttonOf(pane, "Merge")).toBeNull();
  fireEvent.click(within(rowsOf(pane)[0] ?? pane).getByRole("checkbox"));
  expect(buttonOf(pane, "Merge")).toBeNull();
  fireEvent.click(within(rowsOf(pane)[2] ?? pane).getByRole("checkbox"));
  fireEvent.click(within(pane).getByRole("button", { name: "Merge" }));
  await waitFor(() => expect(pane.querySelectorAll(".reports-call").length).toBe(3));
  expect(app.calls.filter(each => each.method === "feedback.draftMerge").map(each => each.params)).toEqual([{ drafts: ["d2", "d1"] }]);
  expect(pane.querySelectorAll(".reports-note").length).toBe(1);
  expect(says(pane, "boom")).toBe(true);
  expect(says(pane, "bang")).toBe(true);
  expect(says(pane, "crash")).toBe(true);
});

it("af14_engine_and_model_show_in_reports_and_sent_issue_text", async () => {
  const draft: Draft = base(
    "d-em",
    "tool failed",
    [
      { ...call(1000, "boom"), engine: "claude", model: "claude-opus-4-7" },
      { ...call(2000, "bang"), engine: "codex" },
      call(3000, "plain"),
    ],
    [{ ...note(1500, "seen on agy"), engine: "agy", model: "gemini-3.0-pro" }],
  );

  const { sends } = await mount([draft]);

  fireEvent.click(await screen.findByRole("button", { name: "1 report drafted" }));

  const pane = await waitFor(() => {
    const found = document.querySelector<HTMLElement>(".reports-pane");

    if (!found || found.querySelectorAll(".reports-row").length === 0) throw new Error("pane not listed");

    return found;
  });

  await openDraft(pane, "tool failed");

  const callMetas = [...pane.querySelectorAll(".reports-call .reports-meta")].map(el => el.textContent ?? "");

  expect(callMetas).toEqual([
    reportsCopy.stamp(1000, "alpha", "claude", "claude-opus-4-7"),
    reportsCopy.stamp(2000, "alpha", "codex"),
    reportsCopy.stamp(3000, "alpha"),
  ]);

  const noteMeta = pane.querySelector(".reports-note .reports-meta")?.textContent ?? "";

  expect(noteMeta).toBe(reportsCopy.stamp(1500, "alpha", "agy", "gemini-3.0-pro"));

  fireEvent.click(within(pane).getByRole("button", { name: "Send" }));

  const field = await waitFor(() => {
    const found = document.querySelector<HTMLTextAreaElement>(".feedback-form textarea");

    if (!found || found.value === "") throw new Error("dialog not filled");

    return found;
  });

  const expectedText = draftText("tool failed", draft);

  expect(field.value).toBe(expectedText);
  fireEvent.click(sendOf());
  await waitFor(() => expect(sends).toHaveLength(1));
  expect(sends[0]).toMatchObject({ text: expectedText });
});

const need = (scope: HTMLElement, name: string) => {
  const found = buttonOf(scope, name);

  if (!found) throw new Error(`no ${name}`);

  return found;
};

const textareaOrPane = (pane: HTMLElement) => pane.appendChild(document.createElement("textarea"));

const choose = (pane: HTMLElement, ...at: number[]) => at.forEach(index => fireEvent.click(within(rowsOf(pane)[index] ?? pane).getByRole("checkbox")));

it("af32_the_bar_offers_drop_and_clear_at_one_and_merge_at_two", async () => {
  await mount();

  const pane = await openPane();

  expect(buttonOf(pane, "Drop 1")).toBeNull();
  choose(pane, 0);
  expect(says(pane, "1 selected")).toBe(true);
  expect(buttonOf(pane, "Drop 1")).not.toBeNull();
  expect(buttonOf(pane, "Clear")).not.toBeNull();
  expect(buttonOf(pane, "Merge")).toBeNull();
  choose(pane, 1);
  expect(says(pane, "2 selected")).toBe(true);
  expect(buttonOf(pane, "Merge")).not.toBeNull();
  expect(buttonOf(pane, "Drop 2")).not.toBeNull();
  fireEvent.click(need(pane, "Clear"));
  expect(buttonOf(pane, "Drop 2")).toBeNull();
});

it("af32_drop_removes_every_chosen_draft_and_undo_restores_all_with_calls_and_notes", async () => {
  const { app } = await mount();
  const pane = await openPane();

  choose(pane, 0, 1);
  fireEvent.click(need(pane, "Drop 2"));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(1));
  expect(says(pane, "2 reports dropped")).toBe(true);
  fireEvent.click(await within(pane).findByRole("button", { name: "Undo" }));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(3));
  expect(app.calls.filter(each => each.method === "feedback.draftRestore")).toHaveLength(2);
  expect(says(rowsOf(pane)[0], "2 calls")).toBe(true);
  expect(says(rowsOf(pane)[0], "1 note")).toBe(true);
});

it("af32_the_dropped_line_lasts_eight_seconds_and_raises_no_toast", async () => {
  await mount();

  const pane = await openPane();

  choose(pane, 0);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  fireEvent.click(need(pane, "Drop 1"));
  await within(pane).findByRole("button", { name: "Undo" });
  expect(says(pane, "1 report dropped")).toBe(true);
  expect(pane.querySelector("[role=alert]")).toBeNull();
  vi.advanceTimersByTime(7900);
  expect(buttonOf(pane, "Undo")).not.toBeNull();
  vi.advanceTimersByTime(200);
  await waitFor(() => expect(buttonOf(pane, "Undo")).toBeNull());
});

it("af32_a_partial_failure_keeps_only_the_failed_rows_chosen_with_the_error", async () => {
  const { app } = await mount();
  const pane = await openPane();
  const ok = app.handlers["feedback.draftDrop"];

  app.handlers["feedback.draftDrop"] = (params: DraftId) => {
    if (params.draft === "d1") throw new RpcError(-32000, "disk full");

    return ok?.(params) ?? null;
  };

  choose(pane, 1, 2);
  fireEvent.click(need(pane, "Drop 2"));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(2));
  expect(rowsOf(pane).filter(row => within(row).getByRole("checkbox").getAttribute("aria-checked") === "true" || within(row).getByRole<HTMLInputElement>("checkbox").checked).map(row => row.dataset.draft)).toEqual(["d1"]);
  expect(says(pane, "1 selected")).toBe(true);
  await waitFor(() => expect(says(document.body, "disk full")).toBe(true));
});

it("af32_backspace_drops_and_escape_clears_but_not_while_typing", async () => {
  const { app } = await mount();
  const pane = await openPane();

  fireEvent.keyDown(pane, { key: "Backspace" });
  expect(app.calls.some(each => each.method === "feedback.draftDrop")).toBe(false);
  choose(pane, 0);
  fireEvent.keyDown(pane, { key: "Escape" });
  await waitFor(() => expect(buttonOf(pane, "Drop 1")).toBeNull());
  choose(pane, 0);
  fireEvent.keyDown(textareaOrPane(pane), { key: "Backspace" });
  expect(app.calls.some(each => each.method === "feedback.draftDrop")).toBe(false);
  fireEvent.keyDown(pane, { key: "Backspace" });
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(2));
  expect(app.calls.filter(each => each.method === "feedback.draftDrop")).toHaveLength(1);
});

it("af32_after_a_drop_or_clear_focus_lands_on_a_remaining_row", async () => {
  await mount();

  const pane = await openPane();

  choose(pane, 0);
  fireEvent.click(need(pane, "Drop 1"));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(2));
  expect(document.activeElement).toBe(within(rowsOf(pane)[0] ?? pane).getByRole("checkbox"));
  choose(pane, 1);
  fireEvent.click(need(pane, "Clear"));
  expect(document.activeElement).toBe(within(rowsOf(pane)[1] ?? pane).getByRole("checkbox"));
});

const failing = (app: Awaited<ReturnType<typeof mount>>["app"], ...ids: string[]) => {
  const ok = app.handlers["feedback.draftDrop"];

  app.handlers["feedback.draftDrop"] = (params: DraftId) => {
    if (ids.includes(params.draft)) throw new RpcError(-32000, "disk full");

    return ok?.(params) ?? null;
  };
};

it("af33_a_partial_failure_shows_undo_for_the_drafts_that_dropped", async () => {
  const { app } = await mount();
  const pane = await openPane();

  failing(app, "d1");
  choose(pane, 0, 1, 2);
  fireEvent.click(need(pane, "Drop 3"));
  await waitFor(() => expect(says(document.body, "disk full")).toBe(true));
  expect(says(pane, "2 reports dropped")).toBe(true);
  expect(buttonOf(pane, "Undo")).not.toBeNull();
  expect(rowsOf(pane)).toHaveLength(1);
});

it("af33_undo_after_a_partial_failure_restores_only_the_dropped", async () => {
  const { app } = await mount();
  const pane = await openPane();

  failing(app, "d1");
  choose(pane, 0, 1, 2);
  fireEvent.click(need(pane, "Drop 3"));
  fireEvent.click(await within(pane).findByRole("button", { name: "Undo" }));
  await waitFor(() => expect(rowsOf(pane)).toHaveLength(3));
  expect(app.calls.filter(each => each.method === "feedback.draftRestore")).toHaveLength(2);
  expect(rowsOf(pane).map(row => row.dataset.draft).sort()).toEqual(["d1", "d2", "d3"]);
});

it("af33_a_drop_that_fails_for_every_draft_offers_no_undo", async () => {
  const { app } = await mount();
  const pane = await openPane();

  failing(app, "d1", "d2");
  choose(pane, 0, 2);
  fireEvent.click(need(pane, "Drop 2"));
  await waitFor(() => expect(says(document.body, "disk full")).toBe(true));
  expect(buttonOf(pane, "Undo")).toBeNull();
  expect(rowsOf(pane)).toHaveLength(3);
});

it("af34_a_second_drop_replaces_the_undo_line_and_undo_restores_only_it", async () => {
  const { app } = await mount();
  const pane = await openPane();

  choose(pane, 0);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  fireEvent.click(need(pane, "Drop 1"));
  await vi.advanceTimersByTimeAsync(100);
  expect(says(pane, "1 report dropped")).toBe(true);
  await vi.advanceTimersByTimeAsync(5000);
  choose(pane, 0, 1);
  fireEvent.click(need(pane, "Drop 2"));
  await vi.advanceTimersByTimeAsync(100);
  expect(says(pane, "2 reports dropped")).toBe(true);
  await vi.advanceTimersByTimeAsync(5000);
  expect(buttonOf(pane, "Undo")).not.toBeNull();
  fireEvent.click(need(pane, "Undo"));
  await vi.advanceTimersByTimeAsync(100);
  expect(rowsOf(pane)).toHaveLength(2);
  expect(app.calls.filter(each => each.method === "feedback.draftRestore")).toHaveLength(2);
});
