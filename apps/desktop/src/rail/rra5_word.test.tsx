import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { RpcError } from "../app/seam";
import { agent, node } from "../testing/nodes";
import { message } from "../testing/centreFixture";
import { copy } from "./copy";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

type Mounted = Awaited<ReturnType<typeof mountRail>>;

const ping = { pong: true as const, pid: 1, project: "/p", projectKey: "p-1", contract: { fingerprint: "" } };

const word = (name: string) => rowOf(name).querySelector<HTMLElement>(".row-note")?.textContent ?? null;

const clock = () => vi.useFakeTimers({ shouldAdvanceTime: true });

const advance = (ms: number) => { vi.advanceTimersByTime(ms); flush(); };

const open = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 1, clientY: 1 });

const mountPair = (hidden: string[] = []) => mountRail([agent("a", "working", "go", { name: "alpha", order: 0, has_conversation: true }), agent("b", "working", "go", { name: "beta", order: 1, has_conversation: true })], [], undefined, undefined, undefined, undefined, undefined, app => {
  app.handlers["phone.hidden"] = () => hidden;
});

const copyLink = async ({ app }: Mounted) => {
  app.handlers["daemon.ping"] = () => ping;
  open("alpha");
  await app.pickMenu(copy.copyLink);
};

const sendTo = async ({ app }: Mounted) => {
  app.handlers["daemon.ping"] = () => ping;
  app.handlers["message.send"] = () => message(1);
  open("alpha");
  await app.pickMenu(copy.sendTo("beta"));
};

const phone = async ({ app }: Mounted) => {
  app.handlers["phone.setHidden"] = () => null;
  open("alpha");
  await app.pickMenu(copy.phoneAccess);
};

const yolo = async ({ app }: Mounted) => {
  app.handlers["agent.resume"] = () => agent("a", "working", "go", { name: "alpha", yolo: true });
  open("alpha");
  await app.pickMenu(copy.skipPermissions);
};

const table: { name: string; word: string; act: (mounted: Mounted) => Promise<void>; hidden?: string[] }[] = [
  { name: "Copy link", word: copy.copied, act: copyLink },
  { name: "Send to an Agent", word: copy.sent, act: sendTo },
  { name: "Phone access turned off", word: copy.phoneOff, act: phone, hidden: [] },
  { name: "Phone access turned on", word: copy.phoneOn, act: phone, hidden: ["a"] },
  { name: "Skip permissions turned on", word: copy.yoloOn, act: yolo },
];

it.each(table)("rra5_each_action_shows_its_word_after_success $name", async ({ word: expected, act: run, hidden }) => {
  const mounted = await mountPair(hidden);
  clock();

  await run(mounted);

  await waitFor(() => expect(word("alpha")).toBe(expected));
  expect(rowOf("alpha").hasAttribute("data-note")).toBe(true);
  expect(word("beta")).toBe("");
});

it("rra5_each_action_shows_its_word_after_success Skip permissions turned off", async () => {
  const mounted = await mountRail([agent("a", "working", "go", { name: "alpha", yolo: true })]);
  clock();
  mounted.app.handlers["agent.resume"] = () => agent("a", "working", "go", { name: "alpha", yolo: false });

  open("alpha");
  await mounted.app.pickMenu(copy.skipPermissions);

  await waitFor(() => expect(word("alpha")).toBe(copy.yoloOff));
});

it("rra5_each_action_shows_its_word_after_success Call it a day for 2 Agents", async () => {
  const { app } = await mountRail([
    node("w", { kind: "workstream", name: "ship" }),
    agent("a", "working", "go", { name: "alpha", parent: "w", order: 0, can_call_it_a_day: true }),
    agent("b", "working", "go", { name: "beta", parent: "w", order: 1, can_call_it_a_day: true }),
  ]);

  clock();
  app.handlers["agent.callItADay"] = () => ({ asked: ["a", "b"], kept: [] });

  open("ship");
  await app.pickMenu(copy.callItADayFor(2));

  await waitFor(() => expect(word("ship")).toBe(copy.askTip(2)));
  expect(railCallsTo(app, "agent.callItADay")).toEqual([{ scope: "w" }]);
});

it("rra5_the_word_is_a_status_with_no_motion", async () => {
  const mounted = await mountPair();
  clock();

  await copyLink(mounted);
  await waitFor(() => expect(word("alpha")).toBe(copy.copied));

  expect(within(rowOf("alpha")).getByRole("status").textContent).toBe(copy.copied);
});

it("rra5_the_age_returns_after_1500_ms", async () => {
  const { app, rail } = await mountPair();
  clock();
  const noted = () => rowOf("beta").hasAttribute("data-note");
  app.handlers["daemon.ping"] = () => ping;

  expect(noted()).toBe(false);
  open("beta");
  await app.pickMenu(copy.copyLink);
  await waitFor(() => expect(word("beta")).toBe(copy.copied));

  expect(noted()).toBe(true);
  advance(1450);
  expect(word("beta")).toBe(copy.copied);

  advance(50);
  expect(word("beta")).toBe("");
  expect(rowOf("beta").hasAttribute("data-note")).toBe(false);
  rail.select("a");
  fireEvent.focusOut(rowOf("beta"), { relatedTarget: document.body });
  fireEvent.pointerLeave(rowOf("beta"));
  await waitFor(() => expect(noted()).toBe(false));
});

it("rra5_a_newer_word_restarts_the_timer", async () => {
  const mounted = await mountPair();
  clock();

  await copyLink(mounted);
  await waitFor(() => expect(word("alpha")).toBe(copy.copied));
  advance(1000);
  await phone(mounted);
  await waitFor(() => expect(word("alpha")).toBe(copy.phoneOff));

  advance(1400);
  expect(word("alpha")).toBe(copy.phoneOff);

  advance(100);
  expect(word("alpha")).toBe("");
});

it("rra5_a_failed_action_shows_no_word", async () => {
  const mounted = await mountPair();
  clock();
  mounted.app.handlers["daemon.ping"] = () => ping;
  mounted.app.handlers["message.send"] = () => { throw new RpcError(-32001, "gone"); };

  mounted.app.handlers["phone.setHidden"] = () => { throw new RpcError(-32001, "no phone"); };

  mounted.app.handlers["agent.resume"] = () => { throw new RpcError(-32001, "no resume"); };

  mounted.app.clipboardFailure = new Error("denied");

  for (const label of [copy.copyLink, copy.sendTo("beta"), copy.phoneAccess, copy.skipPermissions]) {
    open("alpha");
    await mounted.app.pickMenu(label);
    await vi.advanceTimersByTimeAsync(50);
  flush();
  }

  expect(word("alpha")).toBe("");
  expect(rowOf("alpha").hasAttribute("data-note")).toBe(false);
  expect(railCallsTo(mounted.app, "message.send")).toHaveLength(1);
  expect(railCallsTo(mounted.app, "phone.setHidden")).toHaveLength(1);
  expect(railCallsTo(mounted.app, "agent.resume")).toHaveLength(1);
});

it("rra5_the_word_waits_for_the_call", async () => {
  const mounted = await mountPair();
  clock();
  let finish: () => void = () => {};

  mounted.app.handlers["phone.setHidden"] = () => new Promise<null>(resolve => { finish = () => resolve(null); });

  open("alpha");
  await mounted.app.pickMenu(copy.phoneAccess);
  await waitFor(() => expect(railCallsTo(mounted.app, "phone.setHidden")).toHaveLength(1));
  await vi.advanceTimersByTimeAsync(100);
  flush();

  expect(word("alpha")).toBe("");

  finish();
  await waitFor(() => expect(word("alpha")).toBe(copy.phoneOff));
});
