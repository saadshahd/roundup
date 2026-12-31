import { cleanup, screen, within } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import type { CurrentPanel } from "@contracts/extension/CurrentPanel";
import { mountCentre } from "../testing/centreFixture";

afterEach(cleanup);

const extension: RailNode = { id: "ext:/hum", name: "hum", parent: null, order: 0, kind: "extension", state: "running", health: null, panel: true };

const shown: CurrentPanel = {
  dir: "/hum", render: "r1",
  panel: { root: "root", elements: {
    root: { kind: "stack", children: ["head", "ask", "types"] },
    head: { kind: "heading", text: "1 needs you" },
    ask: { kind: "wait-row", icon: "message-circle-question", title: "Review the change", children: ["askHead"] },
    askHead: { kind: "decision-head", question: "Review the change" },
    types: { kind: "button", label: "Types of work", action: { name: "hum.types-of-work", args: {} } },
  } },
};

it("hu208_a_quiet_button_opens_it_where_there_was_a_todo", async () => {
  await mountCentre([extension], { select: extension.id, prepare: app => { app.handlers["panel.read"] = () => shown; } });

  const option = await screen.findByRole("option");
  // SAFETY: the option is drawn inside the extension panel section.
  const last = within(option.closest(".extension-panel") as HTMLElement).getAllByRole("button").at(-1);

  expect(last?.compareDocumentPosition(option)).toBe(Node.DOCUMENT_POSITION_PRECEDING);
});
