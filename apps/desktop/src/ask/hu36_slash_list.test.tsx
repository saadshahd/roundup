import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import type { SessionCommand } from "@contracts/agent/SessionCommand";
import type { RailNode } from "@contracts/agent/RailNode";
import { mountAskBar, input, openAsk } from "./askFixture";
import { agent } from "../testing/nodes";

afterEach(cleanup);

const command = (name: string, over: Partial<SessionCommand> = {}): SessionCommand => ({ name, description: `${name} does it`, argumentHint: "", aliases: [], builtin: false, ...over });

const MAC = [command("find-asset"), command("fix-regression"), command("toolbox:profiling"), command("compact", { builtin: true })];

const CI = [command("lintkit:compose"), command("compact", { builtin: true })];

const hum: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 5, kind: "extension", state: "running", health: null, panel: true };

const onBranch = (id: string, branch: string): RailNode => ({ ...agent(id, "working", "busy", { name: id }), worktree: { path: `/w/${id}`, branch, base: "main", adopted: false } });

const onCi = (id: string, branch: string): RailNode => ({ ...agent(id, "working", "busy", { name: id }), place: { type: "github-ci", repo: "o/r", run: "1", branch } });

const setup = async () => {
  const mounted = await mountAskBar([], null, [hum, onBranch("mac", "hum/140"), onCi("ci", "hum/141")]);

  mounted.app.handlers["extension.capabilities"] = () => [{ dir: "/hum", name: "hum", asked: [], granted: ["asks"], waiting: [] }];
  mounted.app.handlers["agent.commands"] = ({ id }: { id: string }) => ({ commands: id === "mac" ? MAC : CI });
  mounted.app.handlers["ask.send"] = request => ({ id: "asked", text: request.text, at: 0n, parts: [] });
  await openAsk();

  return mounted;
};

const field = () => {
  const found = input();

  if (!found) throw new Error("the Ask input is not mounted");

  return found;
};

const type = (text: string) => { field().focus(); fireEvent.input(field(), { target: { value: text } }); field().setSelectionRange(text.length, text.length); fireEvent.select(field()); };

const names = async () => within(await screen.findByRole("listbox")).getAllByRole("option").map(item => item.querySelector(".app-mention-name")?.textContent);

describe("HU36 typing / lists the session's commands", () => {
  it("hu36_slash_lists_the_sessions_commands_in_each_field", async () => {
    await setup();
    type("@hum #140 /fi");
    await waitFor(async () => expect(await names()).toEqual(["/find-asset", "/fix-regression", "/toolbox:profiling"]));

    type("@hum #141 /com");
    await waitFor(async () => expect(await names()).toEqual(["/lintkit:compose", "/compact"]));
  });

  it("hu36_slash_lists_nothing_outside_an_ask_naming_a_todo", async () => {
    await setup();
    type("/fi");
    await waitFor(() => expect(field().value).toBe("/fi"));
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("hu36_picking_a_row_inserts_its_name", async () => {
    await setup();
    type("@hum #140 /fi");
    fireEvent.click(await screen.findByRole("option", { name: /fix-regression/ }));
    await waitFor(() => expect(field().value).toBe("@hum #140 /fix-regression "));
  });

  it("hu36_enter_completes_and_the_next_enter_sends", async () => {
    const { app } = await setup();
    type("@hum #140 /fix");
    await screen.findByRole("listbox");
    fireEvent.keyDown(field(), { key: "Enter" });
    await waitFor(() => expect(field().value).toBe("@hum #140 /fix-regression "));
    expect(app.calls.filter(call => call.method === "ask.send")).toHaveLength(0);
    fireEvent.keyDown(field(), { key: "Enter" });
    await waitFor(() => expect(app.calls.filter(call => call.method === "ask.send")).toHaveLength(1));
  });

  it("hu36_escape_closes_the_list_before_the_ask_bar", async () => {
    await setup();
    type("@hum #140 /fi");
    await screen.findByRole("listbox");
    fireEvent.keyDown(field(), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    expect(input()).not.toBeNull();
  });
});
