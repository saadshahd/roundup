// oxlint-disable anti-slop/no-new-web-assertions
import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { RailNode } from "@contracts/agent/RailNode";
import { mountCentre } from "../testing/centreFixture";
import { extensionLabel } from "./label";

afterEach(cleanup);

type State = "running" | "starting" | "restarting" | "stopped" | "refused";

const node = (state: State, name = "hum"): RailNode =>
  ({ id: `ext:/${name}`, name, parent: null, order: 0, kind: "extension", state, health: null, panel: false });

const rowOf = async (name: string): Promise<HTMLElement> => {
  const found = await waitFor(() => {
    const row = document.querySelector<HTMLElement>(`.rail-row[data-id="ext:/${name}"]`);

    if (!row) throw new Error("no row");

    return row;
  });

  return found;
};

it("erw2_the_row_holds_only_the_icon_and_the_name", async () => {
  for (const state of ["running", "stopped", "refused"] as const) {
    await mountCentre([node(state)], {});

    const row = await rowOf("hum");

    expect(row.querySelector("[role=img], .row-age, .row-tail, .action-slot, .row-icons")).toBeNull();
    expect(row.textContent).toBe("Hum");
    cleanup();
  }
});

it("erw3_stopped_and_refused_dim_the_icon_and_name", async () => {
  for (const [state, dim] of [["running", false], ["starting", false], ["restarting", false], ["stopped", true], ["refused", true]] as const) {
    await mountCentre([node(state)], {});
    expect((await rowOf("hum")).hasAttribute("data-dim")).toBe(dim);
    cleanup();
  }
});

it("erw3_a_dim_row_is_still_selectable", async () => {
  await mountCentre([node("stopped")], {});

  const row = await rowOf("hum");

  fireEvent.click(row);
  await waitFor(() => expect(row.getAttribute("aria-selected")).toBe("true"));
  await screen.findByRole("button", { name: "Turn on Hum" });
});

it("erw4_the_accessible_name_ends_in_the_state_word", async () => {
  for (const [state, word] of [["stopped", /Stopped$/], ["refused", /Refused$/], ["running", /Mode$/], ["starting", /Mode$/]] as const) {
    await mountCentre([node(state)], {});
    expect((await rowOf("hum")).getAttribute("aria-label")).toMatch(word);
    cleanup();
  }
});

it("erw5_the_label_capitalises_only_the_first_letter", () => {
  expect(extensionLabel("hum")).toBe("Hum");
  expect(extensionLabel("jiraBoard")).toBe("JiraBoard");
  expect(extensionLabel("1x")).toBe("1x");
  expect(extensionLabel("")).toBe("");
});

it("erw5_the_row_and_the_panel_show_the_capitalised_name", async () => {
  await mountCentre([node("stopped", "jira")], { select: "ext:/jira" });
  await screen.findByRole("button", { name: "Turn on Jira" });
  expect((await rowOf("jira")).textContent).toBe("Jira");
  expect(screen.getByLabelText("Jira panel")).toBeTruthy();
});
