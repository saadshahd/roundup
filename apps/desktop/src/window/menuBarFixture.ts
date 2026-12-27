import type { RailNode } from "@contracts/agent/RailNode";
import { waitFor } from "@solidjs/testing-library";
import { createEffect, createMemo, createRoot, createSignal, flush, onCleanup } from "solid-js";
import { path } from "../header/stripFixture";
import { connectFakeProject } from "../terminal/paneHarness";
import { event } from "../testing/nodes";
import { watchMenuBar } from "./menuBar";

export const menuOf = async (nodes: RailNode[], finished: readonly string[] = []) => {
  const project = { name: "api", path: path("api") };
  const { app, connected } = await connectFakeProject(nodes, [], 0, () => null, project);
  await connected.rail.settled();

  for (const id of finished) app.emit(event({ name: "agent.status", data: { id, attempt: "1", status_revision: "2", status: { kind: "idle", label: "settled", since: Date.now(), finished: "1" } } }));
  flush();

  const dispose = createRoot(dispose => {
    watchMenuBar({
      solid: { createEffect, createMemo, createSignal, onCleanup },
      app,
      tabs: () => [{ project, exit: null, reopenFailure: null, generation: 0 }],
      connection: () => connected,
      select: () => {},
      open: () => {},
      fail: () => {},
      hide: () => {},
    });

    return dispose;
  });

  const menu = await waitFor(() => app.menuBar ?? Promise.reject(new Error("no menu")));
  dispose();

  return menu;
};
