import { cleanup, render, screen } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { flush } from "solid-js";
import { RpcError } from "../app/seam";
import { connectProject, ConnectedProjectContext } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { event, info, node } from "../testing/nodes";
import { mountPane } from "./paneHarness";
import { Pane } from "./Pane";
import { notice, notices } from "../testing/notices";
import { ToastHost } from "../testing/toastHost";

afterEach(cleanup);

describe("u38 empty Pane", () => {
  it("u38_a_selected_agent_shows_no_empty_pane_text", async () => {
    const { connected } = await mountPane([node("a")]);

    connected.rail.select("a");
    flush();

    expect(screen.queryByText("Select an Agent or a Terminal")).toBeNull();
  });

  it("u38_a_failed_output_subscription_hides_the_empty_pane_text_with_nothing_selected", async () => {
    const { app, connected } = await mountPane([node("a")], [info("t-a")]);

    app.outputFailure = new RpcError(-32603, "channel refused");
    connected.rail.select("a");
    flush();
    await screen.findByRole("alert", { name: /^Terminal output stopped\.\s+channel refused$/ });
    connected.rail.select(null);
    flush();

    expect(notices("alert")).toHaveLength(1);
  });

  it("u38_a_failed_initial_rail_tree_shows_no_empty_pane_text", async () => {
    const app = createFakeApp();

    app.handlers["rail.tree"] = () => {
      throw new RpcError(-32603, "daemon is gone");
    };

    const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);

    render(() => (
      <ToastHost><ConnectedProjectContext value={connected}>
        <Pane notice={connected.rail.failure()} />
      </ConnectedProjectContext></ToastHost>
    ));

    expect(screen.queryByText("Select an Agent or a Terminal")).toBeNull();
  });
});
