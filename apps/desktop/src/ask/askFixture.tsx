// fallow-ignore-file duplicate-export -- press supplies Ask slash-key codes; switcherFixture supplies letter-key codes. Tests import each directly.
import { createSignal, flush } from "solid-js";
import { expect } from "vitest";
import { makeEventListener } from "@solid-primitives/event-listener";
import { render, waitFor } from "@solidjs/testing-library";
import type { Ask } from "@contracts/ask/Ask";
import type { RailNode } from "@contracts/agent/RailNode";
import { DrawerHost } from "../drawer/DrawerHost";
import type { AskRouting } from "../state/asks";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createNow, DisplayClockContext } from "../state/clock";
import { createFakeApp } from "../testing/fakeApp";
import { shownText } from "../testing/rowTip";
import { ToastHost } from "../testing/toastHost";
import { agent, door, workstream } from "../testing/nodes";
import { createRailState } from "../state/rail";
import { Pane } from "../terminal/Pane";
import { fakeEmulators } from "../terminal/paneHarness";
import { AskBar } from "./AskBar";

const TREE: RailNode[] = [
  door("lead", "idle", "idle", { name: "lead" }),
  agent("ann", "working", "busy", { parent: "lead", name: "Ann" }),
  door("ops", "needs-you", "asks", { order: 1, name: "ops" }),
  workstream("docs", { order: 2, name: "docs" }),
];

export const mountAskBar = async (asks: Ask[] = [], selected: string | null = null, tree: RailNode[] | Promise<RailNode[]> = structuredClone(TREE), pane = false, path = `/ask-${crypto.randomUUID()}`, reducedMotion = false, viewing = () => true, routing?: AskRouting) => {
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => tree instanceof Promise ? [] : tree;
  app.handlers["ask.list"] = () => asks;

  app.handlers["terminal.snapshot"] = () => ({ cols: 100, rows: 30, after: 0, data: "existing output" });
  app.handlers["terminal.resize"] = () => null;
  const { factory } = fakeEmulators();
  const connected = await connectProject(app, { name: "p", path }, () => reducedMotion, () => 0, undefined, undefined, undefined, viewing, undefined, routing);
  await connected.rail.settled();

  connected.showView("workstreams");


  if (tree instanceof Promise) {
    app.handlers["rail.tree"] = () => tree;
    connected.rail = createRailState(app, connected.events);
  }

  if (selected !== null) connected.rail.select(selected);

  const view = render(() => {
    const [visible, setVisible] = createSignal(document.visibilityState !== "hidden");

    makeEventListener(document, "visibilitychange", () => setVisible(document.visibilityState !== "hidden"));

    return <DisplayClockContext value={createNow(() => Date.now(), () => false, visible).subscribe}><ToastHost><ConnectedProjectContext value={connected}>
      <DrawerHost drawer={connected.drawer} reducedMotion={() => true} />
      <button type="button" class="outside">outside</button>
      <div class="centre-stack">{pane && <Pane createEmulator={factory} notice={connected.rail.failure()} retryNotice={() => void connected.rail.refresh({ terminals: true })} />}<AskBar /></div>
    </ConnectedProjectContext></ToastHost></DisplayClockContext>;
  });

  await connected.rail.settled();


  return { app, connected, unmount: view.unmount };
};

export const ask = (id: string, at: number, parts: Ask["parts"], text = parts.map((part) => part.text).join(" ")): Ask => ({ id, text, at: BigInt(at), parts });

export const input = (): HTMLTextAreaElement | null => document.querySelector<HTMLTextAreaElement>(".ask-input");

export const rowTexts = (): string[] => [...document.querySelectorAll(".ask-row")].map((row) => [...row.querySelectorAll(".ask-text, .ask-where, .ask-state")].map((part) => shownText(part).trim()).join(" | "));

export const press = (key: string, init: KeyboardEventInit = {}, target: EventTarget = document.activeElement ?? document.body): KeyboardEvent => {
  const event = new KeyboardEvent("keydown", { key, code: key === "/" ? "Slash" : key, bubbles: true, cancelable: true, ...init });

  target.dispatchEvent(event);
  flush();

  return event;
};

export const openAsk = async (): Promise<void> => {
  for (let attempt = 0; attempt < 8; attempt++) {
    press("/", { metaKey: true }, document.querySelector(".outside") ?? document.body);

    try {
      await waitFor(() => expect(input()).not.toBeNull(), { timeout: 250 });

      return;
    } catch {}
  }

  await waitFor(() => expect(input()).not.toBeNull());
};
