import { DisplayClockContext } from "../state/clock";
import { ToastHost } from "./toastHost";
import type { Accessor } from "solid-js";
import type { DaemonExit } from "../app/seam";
import { render } from "@solidjs/testing-library";
import type { RailNode } from "@contracts/agent/RailNode";
import type { Message } from "@contracts/message/Message";
import { Rail } from "../rail/Rail";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { fakeEmulators } from "../terminal/paneHarness";
import { Pane } from "../terminal/Pane";
import { ExtensionCentre } from "../extensions/Panel";
import { createFakeApp } from "./fakeApp";
import type { FakeApp } from "./fakeApp";
import { info, NOW, USER } from "./nodes";
import { Pads } from "../pads/Pads";
import { Todos } from "../todos/Todos";
import { isDoor } from "../state/doorNode";

export const message = (id: number, over: Partial<Message> = {}): Message => ({
  id,
  from: { kind: "agent", id: "a", parent: null },
  to: "b",
  kind: "note",
  body: `body ${id}`,
  replyTo: null,
  status: "delivered",
  reason: null,
  at: NOW,
  ...over,
});

type Options = { messages?: Message[]; reducedMotion?: boolean; failure?: Error; select?: string | null; daemonExit?: Accessor<DaemonExit | null>; fold?: "closed"; prepare?: (app: FakeApp) => void };

export const mountCentre = async (tree: RailNode[], options: Options = {}) => {
  const app = createFakeApp();

  app.handlers["rail.tree"] = () => tree;
  app.handlers["terminal.list"] = () => tree.flatMap((node) => (isDoor(node) && node.terminal_id ? [info(node.terminal_id)] : []));
  app.handlers["terminal.write"] = () => null;
  app.handlers["terminal.resize"] = () => null;
  app.handlers["terminal.snapshot"] = () => ({ cols: 100, rows: 30, after: 0, data: "" });
  app.handlers["message.list"] = () => options.messages ?? [];
  app.handlers["message.send"] = (params) => message(99, { from: USER, to: params.to, body: params.body });
  /** A selected Workstream shows only its own, so the fixture's items sit in the first one. */
  const home = tree.find((node) => node.kind === "workstream")?.id ?? null;
  app.handlers["todo.list"] = () => [{ id: 1, title: "todo 1", body: "", done: false, revision: 1, blockers: [], blocked: false, created_at: 0, updated_at: 0, creator: USER, home, owner: null, refs: [], priority: null, pr: null }];
  app.handlers["pad.list"] = () => [{ incarnation: "fixture-1", name: "notes",  text: "", updated_at: 0, revision: 1, home, creator: { kind: "user" as const, id: "you", parent: null }, visibility: "shown" as const }];

  options.prepare?.(app);

  const reduced = options.reducedMotion ?? false;
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => reduced, () => NOW, options.daemonExit);
  await connected.rail.settled();
  const { factory, made } = fakeEmulators();

  const view = render(() => (
    <DisplayClockContext value={() => () => 0}><ToastHost><ConnectedProjectContext value={connected}>
      <div class="window">
        <section class="rail"><Rail /></section>
        <section class="centre">
          <div class="centre-stack">
            <Pane createEmulator={factory} />
            <ExtensionCentre />
          </div>
        </section>
        <section class="shelf"><Todos /><Pads /></section>
      </div>
    </ConnectedProjectContext></ToastHost></DisplayClockContext>
  ));

  await connected.rail.settled();

  const opened = options.select === undefined ? tree.find((node) => node.kind === "workstream" || node.parent === null)?.id : options.select;

  if (opened !== undefined && opened !== null) connected.rail.select(opened);

  return { app, connected, emulators: made, ...view };
};
