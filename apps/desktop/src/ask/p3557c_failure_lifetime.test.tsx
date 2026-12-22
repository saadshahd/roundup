import { event } from "../testing/nodes";
import { flush } from "solid-js";
import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Deliverable } from "@contracts/deliverable/Deliverable";
import { notices } from "../testing/notices";
import { ask, input, mountAskBar as mountQuiet, openAsk } from "./askFixture";

import { RpcError } from "../app/seam";

const mountAskBar = async (...args: Parameters<typeof mountQuiet>) => {
  const mounted = await mountQuiet(...args);

  await openAsk();

  return mounted;
};

afterEach(cleanup);

it("p3557c_failure_lifetime_ask_rows", async () => {
  const waiting = (text: string) => ({ text, placement: { kind: "unclear" as const, question: "Which?", candidates: ["lead", "ops"] }, state: "waiting" as const });
  const { app } = await mountAskBar([ask("a1", 1, [waiting("first"), waiting("second")])]);
  const lines = () => [...document.querySelectorAll(".ask-row")].map(row => row.querySelector(".ask-back .mounted-line")?.textContent ?? null);

  app.handlers["ask.pick"] = () => { throw new Error("pick refused"); };

  await waitFor(() => expect(document.querySelectorAll(".ask-row")).toHaveLength(2));
  fireEvent.click(document.querySelectorAll<HTMLButtonElement>(".ask-row")[0]!.querySelector<HTMLButtonElement>(".ask-choices button")!);
  flush();
  await waitFor(() => expect(lines()[0]).not.toBeNull());
  expect(lines()[1]).toBeNull();

  fireEvent.click(within(document.querySelectorAll<HTMLElement>(".ask-row")[0]!).getByRole("button", { name: "Dismiss" }));
  flush();
  await waitFor(() => expect(lines()).toEqual([null, null]));

  fireEvent.click(document.querySelectorAll<HTMLButtonElement>(".ask-row")[0]!.querySelector<HTMLButtonElement>(".ask-choices button")!);
  flush();
  await waitFor(() => expect(lines()[0]).not.toBeNull());
  app.handlers["ask.pick"] = () => ask("a1", 1, [{ text: "first", placement: { kind: "routed", workstream: "lead" }, state: "queued" }, waiting("second")]);
  fireEvent.click(document.querySelectorAll<HTMLButtonElement>(".ask-row")[0]!.querySelector<HTMLButtonElement>(".ask-choices button")!);
  flush();
  await waitFor(() => expect(lines()[0]).toBeNull());
});

const published = (n: number): Deliverable => ({
  id: `publication-${n}`, project: "project-original", maker: { kind: "agent", id: "gone", parent: null }, maker_name: "Review", home: null,
  title: `Title ${n}`, published_at: 1792713600000,
  target: { kind: "pad", name: "pad", incarnation: "inc", revision: n, sha256: `hash-${n}`, length: 10 },
});

it("p3557c_failure_lifetime_ask_bar_deliverables", async () => {
  const { app, connected } = await mountQuiet();
  connected.showView("made");
  let records = [published(1), published(2)];

  app.handlers["deliverable.list"] = () => records;
  app.handlers["deliverable.resolve"] = ({ id }) => id === "publication-1" ? { kind: "unavailable", cause: "missing-revision" } : { kind: "retained", path: "/p", sha256: "h" };
  app.emit(event({ name: "deliverable.changed" }));
  flush();
  const made = await screen.findByRole("region", { name: "Made" });
  const rows = () => within(made).getAllByRole("listitem");
  const lines = () => notices("alert").map(shown => shown.textContent);

  const open = (i: number) => {
    fireEvent.click(within(rows()[i]!).getAllByRole("button")[0]!);
    flush();
  };

  await waitFor(() => expect(rows()).toHaveLength(2));
  open(0);
  await waitFor(() => expect(lines()).toHaveLength(1));
  screen.getByRole("alert", { name: /the saved version is missing/ });

  open(1);
  await waitFor(() => expect(made.getAttribute("aria-busy")).toBe("false"));
  expect(lines()).toHaveLength(1);
  screen.getByRole("alert", { name: /the saved version is missing/ });

  fireEvent.click(within(screen.getByRole("region", { name: "Updates" })).getByRole("button", { name: "Dismiss" }));
  flush();
  await waitFor(() => expect(lines()).toEqual([]));

  open(0);
  await waitFor(() => expect(lines()).toHaveLength(1));
  app.handlers["deliverable.resolve"] = () => ({ kind: "retained", path: "/p", sha256: "h" });
  open(0);
  await waitFor(() => expect(lines()).toEqual([]));
  await waitFor(() => expect(made.getAttribute("aria-busy")).toBe("false"));

  app.handlers["deliverable.resolve"] = () => ({ kind: "unavailable", cause: "missing-revision" });
  open(0);
  await waitFor(() => expect(lines()).toHaveLength(1));
  await waitFor(() => expect(made.getAttribute("aria-busy")).toBe("false"));
  records = [published(2)];
  app.emit(event({ name: "deliverable.changed" }));
  flush();
  await waitFor(() => expect(rows()).toHaveLength(1));
  await waitFor(() => expect(lines()).toEqual([]));
});

function type(element: HTMLTextAreaElement | HTMLInputElement | null, value: string) {
  fireEvent.input(element!, { target: { value } });
  flush();
}

it("p3557c_failure_lifetime_ask_bar_send_dismiss_once", async () => {
  const { app } = await mountAskBar();
  app.handlers["ask.send"] = () => { throw new RpcError(-32003, "the Daemon refused the ask"); };

  type(input(), "send me");
  fireEvent.keyDown(input()!, { key: "Enter" });
  flush();
  const line = () => document.querySelector(".ask-compose .mounted-line")?.textContent ?? null;
  await waitFor(() => expect(line()).not.toBeNull());

  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  flush();
  await waitFor(() => expect(line()).toBeNull());
  expect(screen.queryByRole("button", { name: "Dismiss" })).toBeNull();
});

it("u5558e_failed_reload_retains_data", async () => {
  const { app, connected } = await mountQuiet();
  connected.showView("made");
  const made = await screen.findByRole("region", { name: "Made" });
  await waitFor(() => expect(made.getAttribute("aria-busy")).toBe("false"));
  expect(within(made).queryAllByRole("listitem")).toHaveLength(0);
  expect(within(made).queryAllByRole("button", { name: /^Open / })).toHaveLength(0);
  app.handlers["deliverable.list"] = () => { throw new RpcError(-32003, "Publication list unavailable"); };

  app.emit(event({ name: "deliverable.changed" }));
  flush();
  await waitFor(() => expect(notices("alert")).toHaveLength(1));
  app.handlers["deliverable.list"] = () => [published(1)];
  app.emit(event({ name: "deliverable.changed" }));
  flush();
  await waitFor(() => expect(within(made).getAllByRole("listitem")).toHaveLength(1));
  expect(app.calls.filter(call => ["deliverable.resolve", "ask.send", "agent.spawn", "terminal.write"].includes(call.method))).toHaveLength(0);
});


it("u5558a_automatic_reload_preserves_focused_publication", async () => {
  const { app, connected } = await mountQuiet();
  connected.showView("made");
  app.handlers["deliverable.list"] = () => [published(1), published(2)];
  app.handlers["deliverable.resolve"] = () => ({ kind: "retained", path: "/retained/publication-1", sha256: "hash-1" });
  app.emit(event({ name: "deliverable.changed" }));
  flush();
  const made = await screen.findByRole("region", { name: "Made" });
  await waitFor(() => expect(made.getAttribute("aria-busy")).toBe("false"));
  const opener = within(made).getByRole("button", { name: "Open Title 1" });
  opener.focus();

  app.handlers["deliverable.list"] = () => [published(3), { ...published(1), home: "ops", title: "Updated result" }, published(2)];
  app.emit(event({ name: "deliverable.changed" }));
  flush();
  await waitFor(() => expect(made.getAttribute("aria-busy")).toBe("false"));
  expect(document.activeElement).toBe(opener);
  expect(within(made).getByRole("button", { name: "Open Updated result" })).toBe(opener);
  fireEvent.keyDown(opener, { key: "Enter" });
  flush();
  await waitFor(() => expect(app.openedTargets).toEqual([{ kind: "path", path: "/retained/publication-1", line: null }]));
  expect(app.calls.filter(call => call.method === "deliverable.resolve").map(call => call.params)).toEqual([{ project: "project-original", id: "publication-1" }]);
});
