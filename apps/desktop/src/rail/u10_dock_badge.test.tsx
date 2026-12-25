import { cleanup } from "@solidjs/testing-library";
import { createRoot, createSignal, flush } from "solid-js";
import { createDockBadge } from "./DockBadge";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { mountRail } from "./railFixture";
import { agent, event, workstream, door, terminal } from "../testing/nodes";
import { appSettings, saveAppSettings } from "../settings/preferences";

afterEach(cleanup);

beforeEach(() => saveAppSettings({ stateAlerts: { ...appSettings().stateAlerts, error: { ...appSettings().stateAlerts.error, badge: true } } }));

describe("u10 Dock badge", () => {
  it("u10_the_badge_counts_agents_needing_you_or_in_error", async () => {
    const { app } = await mountRail([
      agent("a", "needs-you", "x"),
      agent("b", "error", "x"),
      agent("c", "blocked", "x"),
      agent("d", "working", "x"),
    ]);

    expect(app.badges.at(-1)).toBe(2);
  });

  it("u10_there_is_no_badge_at_zero", async () => {
    const { app } = await mountRail([agent("a", "working", "x"), terminal("t"), workstream("g")]);

    expect(app.badges).toEqual([0]);
  });

  it("u10_a_door_that_needs_you_counts", async () => {
    const { app } = await mountRail([door("lead", "needs-you", "x")]);

    expect(app.badges.at(-1)).toBe(1);
  });

  it("u10_the_badge_follows_agent_status_events", async () => {
    const { app, rail } = await mountRail([agent("a", "working", "x"), agent("b", "working", "x")]);

    app.emit(event({ name: "agent.status", data: { status_revision: "2", attempt: "1", id: "a", status: { kind: "needs-you", label: "?", since: 1, finished: "0" } } }));
    app.emit(event({ name: "agent.status", data: { status_revision: "2", attempt: "1", id: "b", status: { kind: "error", label: "!", since: 1, finished: "0" } } }));
    await rail.settled();
    app.emit(event({ name: "agent.status", data: { status_revision: "3", attempt: "1", id: "a", status: { kind: "working", label: "w", since: 2, finished: "0" } } }));
    await rail.settled();

    expect(app.badges).toEqual([0, 1, 2, 1]);
  });

  it("u10_the_badge_is_not_resent_when_the_count_is_unchanged", async () => {
    const { app, rail } = await mountRail([agent("a", "needs-you", "x")]);

    app.emit(event({ name: "agent.status", data: { status_revision: "2", attempt: "1", id: "a", status: { kind: "error", label: "!", since: 1, finished: "0" } } }));
    await rail.settled();

    expect(app.badges).toEqual([1]);
  });

  it("u10_a_change_in_one_project_reads_no_other_projects_rows", () => {
    const read: string[] = [];
    const [rows, setRows] = createSignal([agent("first", "needs-you", "x")], { ownedWrite: true });
    const still = [agent("second", "needs-you", "x")];
    const badges: number[] = [];

    createRoot(dispose => {
      createDockBadge({
        app: { setDockBadge: async count => { badges.push(count); } },
        paths: () => ["/first", "/second"],
        rail: path => ({
          get nodes() { return path === "/first" ? rows() : still; },
          terminals: () => [],
          dismissed: () => {
            read.push(path);

            return false;
          },
        }),
        alerts: () => "all",
        onFailure: () => {},
      });
      flush();
      read.length = 0;
      setRows([agent("first", "working", "x")]);
      flush();

      expect(badges).toEqual([2, 1]);
      expect(read).not.toContain("/second");
      dispose();
    });
  });
});
