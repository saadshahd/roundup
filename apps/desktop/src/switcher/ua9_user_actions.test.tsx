import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import type { ActionRow } from "@contracts/action/ActionRow";
import { RpcError } from "../app/seam";
import { event } from "../testing/nodes";
import { mountToasts } from "../toasts/toastFixture";
import { field, mountSwitcher, openSwitcher, switcherKey as press } from "./switcherFixture";

afterEach(() => { cleanup(); localStorage.clear(); sessionStorage.clear(); });

const user = (name: string, label: string, over: Partial<ActionRow> = {}): ActionRow => ({ name, label, keys: "", args: [], available: true, source: "user", ...over });

const options = (): HTMLElement[] => [...document.querySelectorAll<HTMLElement>('.switcher [role="option"]')];

const actionValues = (): string[] => options().filter(row => row.dataset.value?.startsWith("action:")).map(row => row.dataset.value!);

const show = async () => {
  openSwitcher();
  await waitFor(() => expect(document.activeElement).toBe(field()));
};

const ask = async (query: string) => {
  fireEvent.input(field()!, { target: { value: query } });
  await waitFor(() => expect(field()!.value).toBe(query));
};

it("ua9_user_actions_follow_the_built_in_actions_and_rank_with_them", async () => {
  let rows = [user("user.note", "New note"), user("user.sync", "Sync notes"), user("user.pick", "New pick", { args: [{ key: "t", type: "string", required: true }] })];
  const { app } = await mountSwitcher("ops", undefined, undefined, undefined, { userActions: () => rows });
  await show();
  await ask("new");
  await waitFor(() => expect(actionValues()).toContain("action:user:user.note"));
  expect(actionValues().at(-1)).toBe("action:user:user.note");
  expect(actionValues()).not.toContain("action:user:user.pick");

  await ask("sync");
  expect(actionValues()).toEqual(["action:user:user.sync"]);

  press("Escape", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
  rows = [user("user.other", "New thing")];
  app.emit(event({ name: "action.userChanged" }));
  await show();
  await ask("new");
  await waitFor(() => expect(actionValues()).toContain("action:user:user.other"));
  expect(actionValues()).not.toContain("action:user:user.note");
});

it("ua10_choosing_a_user_action_runs_it_once_by_name", async () => {
  const { app } = await mountSwitcher("ops", undefined, undefined, undefined, { userActions: () => [user("user.deploy", "Deploy site")] });
  app.handlers["action.run"] = () => ({ status: "done" });
  await show();
  fireEvent.input(field()!, { target: { value: "Deploy site" } });
  await waitFor(() => expect(actionValues()).toContain("action:user:user.deploy"));
  press("Enter", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
  expect(app.calls.filter(call => call.method === "action.run").map(call => call.params)).toEqual([{ name: "user.deploy", args: [] }]);
});

it("ua11_a_refusal_and_a_problem_each_raise_one_toast", async () => {
  const notified: unknown[] = [];
  const { app } = await mountSwitcher("ops", undefined, undefined, undefined, { userActions: () => [user("user.deploy", "Deploy site")] }, candidate => notified.push(candidate));

  app.handlers["action.run"] = () => { throw new RpcError(-32602, "Deploy denied: no network."); };

  await show();
  fireEvent.input(field()!, { target: { value: "Deploy site" } });
  await waitFor(() => expect(actionValues()).toContain("action:user:user.deploy"));
  press("Enter", {}, field()!);
  await waitFor(() => expect(notified).toHaveLength(1));
  expect(notified[0]).toMatchObject({ name: "Deploy site", line: "Deploy denied: no network." });

  cleanup();
  vi.useFakeTimers();
  const { app: daemon, toasts } = await mountToasts([]);
  daemon.emit(event({ name: "extension.problem", data: { extension: "deploy-kit", cause: "module.js threw" } }));
  await vi.advanceTimersByTimeAsync(0);
  await vi.advanceTimersToNextFrame();
  expect(toasts().map(card => card.textContent?.trim())).toEqual(["deploy-kit module.js threw"]);
  vi.useRealTimers();
});

it("ua12_user_actions_move_nothing_built_in", async () => {
  let rows: ActionRow[] = [];
  const { app } = await mountSwitcher("ops", undefined, undefined, undefined, { userActions: () => rows });
  await show();
  await ask("new");
  const base = actionValues();
  press("Escape", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());

  rows = [user("agent.new", "New imposter"), user("user.deploy", "New site")];
  app.emit(event({ name: "action.userChanged" }));
  await show();
  await ask("new");
  await waitFor(() => expect(actionValues()).toEqual([...base, "action:user:user.deploy"]));

  press("Escape", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());

  app.handlers["action.userList"] = () => { throw new RpcError(-32000, "boom"); };

  app.emit(event({ name: "action.userChanged" }));
  await show();
  await ask("new");
  await waitFor(() => expect(actionValues()).toEqual(base));
});

it.each([
  ["initial/event", false],
  ["initial/event", true],
  ["event/event", false],
  ["event/event", true],
] as const)("ua13_an_older_reply_cannot_replace_the_later_list (%s, empty=%s)", async (overlap, empty) => {
  const earlier = Promise.withResolvers<ActionRow[]>();
  const later = Promise.withResolvers<ActionRow[]>();
  const read = vi.fn<() => ActionRow[] | Promise<ActionRow[]>>();

  if (overlap === "event/event") read.mockReturnValueOnce([user("user.initial", "Initial action")]);
  read.mockReturnValueOnce(earlier.promise).mockReturnValueOnce(later.promise);
  const { app } = await mountSwitcher("ops", undefined, undefined, undefined, { userActions: read });
  await show();
  await ask("action");

  if (overlap === "event/event") {
    await waitFor(() => expect(actionValues()).toContain("action:user:user.initial"));
    app.emit(event({ name: "action.userChanged" }));
  }

  await waitFor(() => expect(read).toHaveBeenCalledTimes(overlap === "initial/event" ? 1 : 2));
  app.emit(event({ name: "action.userChanged" }));
  await waitFor(() => expect(read).toHaveBeenCalledTimes(overlap === "initial/event" ? 2 : 3));

  const expected = empty ? [] : ["action:user:user.later"];
  later.resolve(empty ? [] : [user("user.later", "Later action")]);
  await later.promise;
  await Promise.resolve();
  await Promise.resolve();
  await waitFor(() => expect(actionValues().filter(value => value.startsWith("action:user:"))).toEqual(expected));

  earlier.resolve([user("user.earlier", "Earlier action")]);
  await earlier.promise;
  await Promise.resolve();
  await Promise.resolve();
  expect(actionValues().filter(value => value.startsWith("action:user:"))).toEqual(expected);

  press("Escape", {}, field()!);
  await waitFor(() => expect(field()).toBeNull());
  await show();
  await ask("action");
  expect(actionValues().filter(value => value.startsWith("action:user:"))).toEqual(expected);
});
