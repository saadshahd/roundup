import { cleanup, fireEvent, render, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import type { Capability } from "@contracts/extension/Capability";
import { ConnectedProjectContext } from "../state/connectedProject";
import { ExtensionCentre } from "../extensions/Panel";
import { createFakeApp } from "../testing/fakeApp";
import { door, workstream } from "../testing/nodes";
import { ToastHost } from "../testing/toastHost";
import { mountAskBar, input, openAsk, press } from "./askFixture";

afterEach(cleanup);

const mode = (name: string, id = `ext:/${name}`): RailNode => ({ id, name, parent: null, order: 5, kind: "extension", state: "running", health: null, panel: true });

const panel: CurrentPanel = {
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["a"] },
    a: { kind: "wait-row", icon: "scan-eye", title: "a", children: ["actions"] },
    actions: { kind: "action-bar", default: "ask", children: ["ask"] },
    ask: { kind: "button", label: "Write a note", action: { name: "ask", args: {}, ask: { item: "140" } }, icon: "square-pen" },
  } },
};

const projects = [{ name: "p", path: "/p" }, { name: "Education", path: "/education" }];

const setup = async (granted: Capability[] = ["asks"], tree: RailNode[] = [door("lead", "idle", "idle", { name: "lead" }), mode("hum"), mode("docs-bot")]) => {
  const routing = { app: { forProject: () => createFakeApp() }, open: () => projects, nodes: () => [], show: () => undefined };
  const mounted = await mountAskBar([], null, tree, false, `/ask-${crypto.randomUUID()}`, false, () => true, routing);

  mounted.app.handlers["extension.capabilities"] = () => tree.flatMap(node => node.kind === "extension" ? [{ dir: node.id.slice(4), name: node.name, asked: [], granted: node.name === "hum" ? granted : [], waiting: [], switch: false }] : []);
  mounted.app.handlers["action.list"] = () => [];
  mounted.app.handlers["panel.read"] = () => panel;
  mounted.app.handlers["panel.click"] = () => null;

  return mounted;
};

const field = () => {
  const found = input();

  if (!found) throw new Error("the Ask input is not mounted");

  return found;
};

const type = (text: string) => fireEvent.input(field(), { target: { value: text } });

const options = async () => within(await screen.findByRole("listbox")).getAllByRole("option").map(item => item.textContent);

describe("u8072a @ also lists an Extension's Mode that is granted asks", () => {
  it("u8072a_at_lists_a_mode_granted_asks_and_no_other", async () => {
    await setup();
    await openAsk();
    type("fix @h");
    expect(await options()).toEqual(["hum"]);
    type("fix @doc");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
  });

  it("u8072a_a_mode_without_the_grant_is_not_listed", async () => {
    await setup([]);
    await openAsk();
    type("fix @h");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
  });

  it("u8072a_picking_a_mode_writes_its_name_and_a_space", async () => {
    await setup();
    await openAsk();
    field().focus();
    type("fix @h now");
    field().setSelectionRange(6, 6);
    fireEvent.select(field());
    fireEvent.click(await screen.findByRole("option", { name: "hum" }));
    await waitFor(() => expect(field().value).toBe("fix @hum now"));
  });

  it("u8072a_a_name_of_a_workstream_and_a_mode_lists_the_workstream", async () => {
    await setup(["asks"], [door("lead", "idle", "idle", { name: "lead" }), workstream("w1", { name: "hum" }), mode("hum")]);
    await openAsk();
    type("fix @hu");
    expect(await options()).toEqual(["hum"]);
  });
});

describe("u8072b a Mode token fixes no Project pick", () => {
  it("u8072b_the_project_pick_hides_while_the_text_names_a_mode", async () => {
    const { app } = await setup();

    app.handlers["ask.place"] = () => [];
    await openAsk();
    type("fix the login");
    await waitFor(() => expect(document.querySelector(".ask-pick")).not.toBeNull());
    type("@hum fix the login ");
    await waitFor(() => expect(document.querySelector(".ask-pick")).toBeNull());
    type("fix the login");
    await waitFor(() => expect(document.querySelector(".ask-pick")).not.toBeNull());
  });
});

const mountPanel = async (draft?: string) => {
  const mounted = await setup(["asks"], [door("lead", "idle", "idle", { name: "lead" }), mode("hum")]);
  const { connected } = mounted;

  render(() => <ToastHost><ConnectedProjectContext value={connected}><ExtensionCentre /></ConnectedProjectContext></ToastHost>);
  connected.rail.select("ext:/hum");

  if (draft !== undefined) {
    await openAsk();
    type(draft);
    press("Escape");
    await waitFor(() => expect(input()).toBeNull());
  }

  return mounted;
};

const note = () => screen.findByRole("button", { name: "Write a note" });

describe("u8072c a panel button holding ask opens the Ask bar on its item", () => {
  it("u8072c_an_ask_button_opens_the_bar_on_the_mode_and_item_and_calls_no_panel_click", async () => {
    const { app } = await mountPanel();

    fireEvent.click(await note());
    await waitFor(() => expect(input()).not.toBeNull());
    expect(field().value).toBe("@hum #140 ");
    expect([field().selectionStart, field().selectionEnd]).toEqual([10, 10]);
    expect(app.calls.filter(call => call.method === "panel.click" || call.method === "ask.send")).toEqual([]);
  });

  it("u8072c_a_draft_stays_with_the_prefix_at_its_start", async () => {
    await mountPanel("fix the login");
    fireEvent.click(await note());
    await waitFor(() => expect(input()).not.toBeNull());
    expect(field().value).toBe("@hum #140 fix the login");
    expect(field().selectionStart).toBe(10);
  });

  it("u8072c_a_second_click_adds_no_second_prefix", async () => {
    await mountPanel();
    fireEvent.click(await note());
    await waitFor(() => expect(input()).not.toBeNull());
    field().setSelectionRange(0, 0);
    fireEvent.click(await note());
    await waitFor(() => expect(field().selectionStart).toBe(10));
    expect(field().value).toBe("@hum #140 ");
  });
});

describe("u8072d Esc closes the bar and the item stays chosen", () => {
  it("u8072d_esc_closes_the_bar_and_keeps_the_chosen_item", async () => {
    const { connected, app } = await mountPanel();
    const button = await note();
    const chosen = connected.panels.chosen("/hum");

    expect(chosen).toBe("a");
    fireEvent.click(button);
    await waitFor(() => expect(input()).not.toBeNull());
    press("Escape");
    await waitFor(() => expect(input()).toBeNull());
    expect(connected.panels.chosen("/hum")).toBe(chosen);
    expect(app.calls.filter(call => call.method === "ask.send")).toEqual([]);
  });
});
