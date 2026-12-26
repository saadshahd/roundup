import { cleanup, fireEvent, waitFor, within } from "@solidjs/testing-library";
import { afterEach, describe, expect, it } from "vitest";
import { RpcError } from "../../app/seam";
import { agent, door, workstream } from "../../testing/nodes";
import { copy } from "../copy";
import { exitedTerminal, mountRail, railCallsTo, rowOf } from "../railFixture";
import { menuBands } from "./rraFixture";

afterEach(cleanup);

const open = (id: string) => fireEvent.contextMenu(rowOf(id), { clientX: 120, clientY: 80 });

const buttons = (id: string, name: string) => within(rowOf(id)).queryAllByRole("button", { name });

describe("rra3 start and resume", () => {
  it("rra3_a_stopped_workstream_offers_one_resume", async () => {
    const { app } = await mountRail([door("a", "done", "stopped", { has_conversation: true, can_resume: true })], [exitedTerminal("a", 0)]);
    app.handlers["rail.startDoor"] = () => door("a", "idle", "ready");

    open("a");
    const first = menuBands(app)[0] ?? [];
    expect(first.filter(label => label === copy.resume)).toHaveLength(1);
    expect(first).not.toContain(copy.startDoor);
    expect(first).not.toContain(copy.restart);
    await app.closeMenu();
    expect(buttons("a", copy.resume)).toHaveLength(1);
    fireEvent.click(buttons("a", copy.resume)[0] ?? document.body);

    await waitFor(() => expect(railCallsTo(app, "rail.startDoor")).toHaveLength(1));
  });

  it("rra3_a_never_started_workstream_offers_start", async () => {
    const { app } = await mountRail([workstream("a")]);

    open("a");

    expect(menuBands(app)[0]).toEqual([`${copy.snooze} ›`, copy.startDoor]);
    expect(buttons("a", copy.startDoor)).toHaveLength(1);
    expect(buttons("a", copy.resume)).toEqual([]);
  });

  it("rra3_a_failed_start_offers_retry", async () => {
    const { app } = await mountRail([workstream("a")]);
    app.handlers["rail.startDoor"] = () => { throw new RpcError(-32003, "no luck"); };

    fireEvent.click(buttons("a", copy.startDoor)[0] ?? document.body);
    await waitFor(() => expect(buttons("a", copy.retryDoor)).toHaveLength(1));
    open("a");

    expect(menuBands(app)[0]).toEqual([`${copy.snooze} ›`, copy.retryDoor]);
    expect(buttons("a", copy.startDoor)).toEqual([]);
  });

  it.each([
    ["can resume", true, true, [copy.resume]],
    ["no conversation", false, false, []],
  ] as const)("rra3_a_stopped_agent_resumes_only_when_it_can: %s", async (_name, conversation, canResume, expected) => {
    const { app } = await mountRail([agent("a", "done", "stopped", { has_conversation: conversation, can_resume: canResume })], [exitedTerminal("a", 0)]);

    open("a");

    expect(menuBands(app).flat().filter(label => label === copy.resume)).toEqual(expected);
    expect(buttons("a", copy.resume).map(() => copy.resume)).toEqual(expected);
  });

  it("rra3_a_stopped_agent_resumes_only_when_it_can: the icon needs can_resume", async () => {
    await mountRail([agent("a", "done", "stopped", { has_conversation: true, can_resume: false })], [exitedTerminal("a", 0)]);

    expect(buttons("a", copy.resume)).toEqual([]);
  });
});
