import { cleanup, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const failed: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: "That did not work: not allowed", panel: true };

const shown: CurrentPanel = {
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["head"] },
    head: { kind: "heading", text: "1 needs you" },
  } },
};

it("hu208_a_press_whose_handler_fails_shows_it_in_the_panel", async () => {
  const { app } = await mountCentre([{ ...failed, health: null }], { select: failed.id, prepare: app => { app.handlers["panel.read"] = () => shown; } });

  await screen.findByText("1 needs you");

  const strip = screen.getAllByRole("status").find(one => one.classList.contains("panel-strip"));

  expect(strip?.textContent).toBe("");

  app.handlers["rail.tree"] = () => [failed];
  app.emit({ name: "rail.changed", actor: { kind: "user", id: "user", parent: null } });

  await waitFor(() => expect(strip?.querySelector("[data-failure]")?.textContent).toBe(failed.health));
});
