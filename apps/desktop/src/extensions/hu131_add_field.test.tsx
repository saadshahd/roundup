import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const rail: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const shown: CurrentPanel = {
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["add", "key"] },
    add: { kind: "input", label: "Give hum a Todo", name: "title" },
    key: { kind: "button", label: "Add", action: { name: "add", args: {} } },
  } },
};

const mount = () => mountCentre([rail], { select: rail.id, prepare: app => {
  app.handlers["panel.read"] = () => shown;
  app.handlers["panel.click"] = () => null;
} });

const clicks = (app: Awaited<ReturnType<typeof mount>>["app"]) => app.calls.filter(call => call.method === "panel.click");

it("hu131_the_add_field_empties_after_an_add", async () => {
  const { app } = await mount();
  const field = await screen.findByLabelText<HTMLInputElement>("Give hum a Todo");

  fireEvent.input(field, { target: { value: "Ship it" } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toMatchObject({ element: "key", inputs: { title: "Ship it" } });
  await waitFor(() => expect(field.value).toBe(""));
});

it("hu131_the_add_button_sends_and_empties_the_field", async () => {
  const { app } = await mount();
  const field = await screen.findByLabelText<HTMLInputElement>("Give hum a Todo");

  fireEvent.input(field, { target: { value: "Next" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => expect(clicks(app)).toHaveLength(1));
  expect(clicks(app)[0]?.params).toMatchObject({ inputs: { title: "Next" } });
  await waitFor(() => expect(field.value).toBe(""));
});

it("hu131_a_blank_title_sends_nothing", async () => {
  const { app } = await mount();
  const field = await screen.findByLabelText<HTMLInputElement>("Give hum a Todo");

  fireEvent.input(field, { target: { value: "   " } });
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));

  expect(clicks(app)).toHaveLength(0);
  expect(field.value).toBe("   ");
});
