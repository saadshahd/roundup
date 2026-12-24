// oxlint-disable anti-slop/no-new-web-assertions
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { ExtensionState } from "@contracts/agent/ExtensionState";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";
import { USER } from "../testing/nodes";

afterEach(cleanup);

const node = (state: ExtensionState, supervision: string | null = null, health: string | null = null): RailNode =>
  ({ id: "ext:/jira", name: "jira", parent: null, order: 0, kind: "extension", state, supervision, health, panel: false });

const shown: CurrentPanel = {
  dir: "/jira", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["title", "go"] },
    title: { kind: "heading", text: "Jira" },
    go: { kind: "button", label: "go", action: { name: "approve", args: {} } },
  } },
};

const mount = async (first: RailNode, current: CurrentPanel | null = null) => {
  let now = first;

  const { app, connected } = await mountCentre([first], { select: first.id, prepare: fake => {
    fake.handlers["panel.read"] = () => current ?? { dir: "/jira", render: null, panel: null };
    fake.handlers["panel.click"] = () => null;
    fake.handlers["action.run"] = () => ({ status: "done" });
  } });

  app.handlers["rail.tree"] = () => [now];

  const turn = async (next: RailNode) => {
    now = next;
    app.emit({ seq: 1, actor: USER, name: "rail.changed" });
    await connected.rail.settled();
    await new Promise(resolve => setTimeout(resolve, 0));
  };

  return { app, turn };
};

it("epr1_a_refused_extension_with_no_panel_shows_its_cause", async () => {
  await mount(node("refused", "Refused: killed by signal 9"));
  await screen.findByText("Jira did not start");
  await screen.findByText("Refused: killed by signal 9");
  expect(document.querySelector(".extension-panel button")).toBeNull();
  expect(screen.queryByText("This Extension has not shown a panel yet.")).toBeNull();
});

it("epr1_a_refused_extension_with_no_supervision_shows_no_line", async () => {
  await mount(node("refused"));
  await screen.findByText("Jira did not start");
  expect(document.querySelector(".extension-panel")?.textContent).toBe("Jira did not start");
});

it("epr1_a_restarting_extension_with_no_panel_shows_its_cause", async () => {
  await mount(node("restarting", "Restarting in 3 s, killed by signal 9"));
  await screen.findByText("Jira is restarting");
  await screen.findByText("Restarting in 3 s, killed by signal 9");
  expect(document.querySelector(".extension-panel button")).toBeNull();
});

it("epr2_a_refused_extension_keeps_its_panel_down_and_sends_no_click", async () => {
  const { app } = await mount(node("refused", "Refused: gone", "all well"), shown);
  const button = await screen.findByRole("button", { name: "go" });

  expect(button.getAttribute("aria-disabled")).toBe("true");
  expect(document.querySelector(".extension-panel")?.hasAttribute("data-down")).toBe(true);
  fireEvent.click(button);
  expect(app.calls.some(call => call.method === "panel.click")).toBe(false);
});

it("epr2_supervision_replaces_the_health_note", async () => {
  await mount(node("refused", "Refused: gone", "all well"), shown);
  await screen.findByRole("button", { name: "go" });
  expect(document.querySelector(".panel-health")?.textContent).toBe("Refused: gone");
  expect(screen.queryByText("all well")).toBeNull();
});

it("epr2_a_restarting_extension_with_a_panel_is_not_dimmed", async () => {
  await mount(node("restarting", "Restarting in 3 s, exited (1)"), shown);
  await screen.findByRole("button", { name: "go" });
  expect(document.querySelector(".extension-panel")?.hasAttribute("data-down")).toBe(false);
  expect(screen.getByRole("button", { name: "go" }).getAttribute("aria-disabled")).toBeNull();
});

it("epr3_a_new_cause_replaces_the_line", async () => {
  const { turn } = await mount(node("restarting", "Restarting in 3 s, exited (1)"));

  await screen.findByText("Restarting in 3 s, exited (1)");
  await turn(node("restarting", "Restarting in 6 s, killed by signal 9"));
  await screen.findByText("Restarting in 6 s, killed by signal 9");
  expect(screen.queryByText("Restarting in 3 s, exited (1)")).toBeNull();
});

it("epr3_the_last_cause_stays_through_starting", async () => {
  const { turn } = await mount(node("restarting", "Restarting in 3 s, exited (1)"));

  await screen.findByText("Jira is restarting");
  await turn(node("starting"));
  expect(screen.getByText("Jira is restarting")).toBeTruthy();
  expect(screen.getByText("Restarting in 3 s, exited (1)")).toBeTruthy();
  expect(screen.queryByText("This Extension has not shown a panel yet.")).toBeNull();
});

it("epr3_running_clears_the_cause", async () => {
  const { turn } = await mount(node("refused", "Refused: gone"));

  await screen.findByText("Jira did not start");
  await turn(node("starting"));
  await turn(node("running"));
  await waitFor(() => expect(screen.queryByText("Jira did not start")).toBeNull());
  expect(screen.queryByText("Refused: gone")).toBeNull();
  expect(screen.getByText("This Extension has not shown a panel yet.")).toBeTruthy();
});

it("epr3_a_refused_extension_is_told_selected_false", async () => {
  const { app, turn } = await mount(node("running"));
  const runs = () => app.calls.filter(call => call.method === "action.run").map(call => call.params);

  app.handlers["action.list"] = () => [{ name: "jira.selected", label: "jira.selected", keys: "", args: [{ key: "selected", type: "boolean", required: true }], available: true }];
  await turn(node("refused", "Refused: gone"));
  await turn(node("running"));
  await waitFor(() => expect(runs()).toContainEqual({ name: "jira.selected", args: [{ key: "selected", value: "true" }] }));
  await turn(node("refused", "Refused: gone"));
  await waitFor(() => expect(runs()).toContainEqual({ name: "jira.selected", args: [{ key: "selected", value: "false" }] }));
});
