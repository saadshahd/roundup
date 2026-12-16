import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { createSignal, flush, useContext } from "solid-js";
import { afterEach, expect, it } from "vitest";
import { ToastQueueContext } from "../ink/messageToast";
import { captureActions } from "../keys/registry";
import { agent } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { connectFakeProject, fakeEmulators } from "../terminal/paneHarness";
import { createProjectPanes } from "../terminal/ProjectPanes";
import { ResumeBar } from "./ResumeBar";

afterEach(cleanup);

it("pm2l_resume_leader_acts_on_the_shown_project", async () => {
  const resumed: string[] = [];
  const connections = new Map<string, Awaited<ReturnType<typeof connectFakeProject>>["connected"]>();

  for (const path of ["/a", "/b"]) {
    const { app, connected } = await connectFakeProject([agent(`x${path}`, "error", "exited", { terminal_id: null, can_resume: true, ended_by: "host_died" })], [], 0, () => null, { name: path.slice(1), path });

    app.handlers["message.reconcileWork"] = ({ id }) => ({ agent: id, actions: [], blocked: [], context: [], pending_checks: [] });
    app.handlers["agent.resume"] = ({ id }) => {
      resumed.push(id);

      return agent(id, "working", "resumed");
    };

    connections.set(path, connected);
  }

  const [active, setActive] = createSignal("/a");

  const Panes = () => {
    const toasts = useContext(ToastQueueContext);

    if (!toasts) throw new Error("ToastHost provides the queue");

    const panes = createProjectPanes({
      active, toasts, connectionOf: path => connections.get(path), createEmulator: () => fakeEmulators().factory, observeTerminal: () => {}, arrival: () => undefined, focusPane: () => {}, notice: () => null, openObject: () => {},
      over: shown => <ResumeBar notify={() => {}} active={shown} projects={() => [...connections.values()]} />,
      header: () => null,
    });

    return <>{panes.view()}</>;
  };

  render(() => <ToastHost><Panes /></ToastHost>);
  flush();
  setActive("/b");
  flush();

  const rows = () => captureActions(document.body).filter(row => row.name === "leader.resume");

  await waitFor(() => expect(rows()).toHaveLength(1));
  rows()[0]?.run();
  await waitFor(() => expect(resumed.toSorted()).toEqual(["x/a", "x/b"]));
});
