import { cleanup, render, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { EndedBy } from "@contracts/agent/EndedBy";
import type { RailNode } from "@contracts/agent/RailNode";
import { INTERNAL_CODE, RpcError } from "../app/seam";
import { captureActions } from "../keys/registry";
import {
  ConnectedProjectContext,
  connectProject,
} from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { agent } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import type { Candidate } from "../toasts/queue";
import { copy } from "./copy";
import { ResumeBar } from "./ResumeBar";

afterEach(cleanup);

/** An Agent whose run ended, as the Daemon reports who ended it. */
const ended = (id: string, by: EndedBy): RailNode =>
  agent(id, "error", "exited", {
    terminal_id: null,
    can_resume: true,
    ended_by: by,
  });

/** Open Projects, each over its own Daemon with its Agents; the key is offered in the first. */
const mount = async (
  projects: Record<string, RailNode[]>,
  refuse: readonly string[] = [],
  gone: readonly string[] = [],
) => {
  const resumed: string[] = [];
  const toasts: Candidate[] = [];

  const connected = await Promise.all(
    Object.entries(projects).map(async ([path, nodes]) => {
      const app = createFakeApp();

      app.handlers["rail.tree"] = () => nodes;
      app.handlers["message.reconcileWork"] = ({ id }) => ({
        agent: id,
        actions: [],
        blocked: [],
        context: [],
        pending_checks: [],
      });
      app.handlers["agent.resume"] = ({ id }) => {
        if (gone.includes(id)) {
          nodes.splice(0, nodes.length, ...nodes.filter((n) => n.id !== id));

          throw new RpcError(-32001, "not found: an Agent that is gone");
        }

        if (refuse.includes(id))
          throw new RpcError(INTERNAL_CODE + 1, "refused");

        resumed.push(id);

        return agent(id, "working", "resumed");
      };

      return connectProject(
        app,
        { name: path, path },
        () => false,
        () => 0,
      );
    }),
  );

  const [first] = connected;

  if (first === undefined) throw new Error("no Project");

  render(() => (
    <ToastHost>
      <ConnectedProjectContext value={first}>
        <ResumeBar
          notify={(candidate) => toasts.push(candidate)}
          active={() => true}
          projects={() => connected}
        />
      </ConnectedProjectContext>
    </ToastHost>
  ));
  await Promise.all(connected.map((each) => each.rail.settled()));

  return { resumed, toasts };
};

const command = () =>
  captureActions(document.body).find((each) => each.name === "leader.resume");

it("u8825a_the_key_resumes_every_agent_an_outside_signal_ended_in_every_project", async () => {
  const { resumed, toasts } = await mount({
    "/p": [ended("a", "host_died"), ended("b", "host_died")],
    "/q": [ended("c", "host_died")],
  });

  await waitFor(() => expect(command()?.label).toBe(copy.title));
  command()?.run();
  await waitFor(() => expect(toasts).toHaveLength(1));

  expect(resumed.toSorted()).toEqual(["a", "b", "c"]);
  expect(toasts[0]).toMatchObject({
    kind: "done",
    line: copy.resumedAgents(3),
  });
});

it("u8825a_a_failed_agent_is_counted_and_the_rest_resume", async () => {
  const { resumed, toasts } = await mount(
    { "/p": [ended("a", "host_died")], "/q": [ended("c", "host_died")] },
    ["c"],
  );

  await waitFor(() => expect(command()).toBeDefined());
  command()?.run();
  await waitFor(() => expect(toasts).toHaveLength(1));

  expect(resumed).toEqual(["a"]);
  expect(toasts[0]).toMatchObject({
    kind: "error",
    line: copy.resumedSome(1, 2),
  });
});

it("u8825a_the_key_leaves_user_stopped_and_guard_ended_agents", async () => {
  const { resumed, toasts } = await mount({
    "/p": [
      ended("a", "user_stop"),
      ended("b", "guard"),
      ended("c", "agent_exit"),
      ended("d", "host_died"),
    ],
  });

  await waitFor(() => expect(command()).toBeDefined());
  command()?.run();
  await waitFor(() => expect(toasts).toHaveLength(1));

  expect(resumed).toEqual(["d"]);
});

it("u11619a_a_removed_agent_leaves_the_rail_and_is_not_counted_failed", async () => {
  const nodes = [ended("a", "host_died"), ended("b", "host_died")];
  const { resumed, toasts } = await mount({ "/p": nodes }, [], ["b"]);

  await waitFor(() => expect(command()).toBeDefined());
  command()?.run();
  await waitFor(() => expect(toasts).toHaveLength(1));

  expect(resumed).toEqual(["a"]);
  expect(nodes.map((node) => node.id)).toEqual(["a"]);
  expect(toasts[0]).toMatchObject({
    kind: "done",
    line: copy.resumedAgents(1),
  });
});
