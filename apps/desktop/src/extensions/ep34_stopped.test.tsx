import { cleanup, fireEvent, screen, waitFor, within } from "@solidjs/testing-library";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, expect, it } from "vitest";
import type { Panel } from "@contracts/extension/Panel";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const kept: Panel[] = JSON.parse(readFileSync(resolve(process.cwd(), "../../extensions/hum/test/panels.json"), "utf8"));

it("ep34_a_stopped_row_draws_dim_and_its_detail_keeps_the_work_and_gives_it_back", async () => {
  const panel = kept[1];

  if (!panel) throw new Error("no kept panel");

  const { app } = await mountCentre(
    [{ id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true }],
    { select: "ext:/hum", prepare: fake => { fake.handlers["panel.read"] = () => ({ dir: "/hum", render: "r1", panel }); fake.handlers["panel.click"] = () => null; } },
  );

  fireEvent.click(await screen.findByRole("button", { name: /dropped/ }));
  const row = (await screen.findByText("Todo 15")).closest<HTMLElement>(".panel-wait");

  if (!row) throw new Error("no stopped row");

  expect(row.getAttribute("data-tone")).toBe("quiet");

  fireEvent.click(row);

  await waitFor(() => expect(row.getAttribute("aria-selected")).toBe("true"));

  const detail = document.querySelector<HTMLElement>(".panel-detail");

  if (!detail) throw new Error("no detail");

  fireEvent.click(within(detail).getByRole("button", { name: "Give it back to hum" }));

  await waitFor(() => expect(app.calls.filter(call => call.method === "panel.click")).toHaveLength(1));
  expect(app.calls.find(call => call.method === "panel.click")).toMatchObject({ params: { render: "r1", element: "wait-15-give-back" } });
});
