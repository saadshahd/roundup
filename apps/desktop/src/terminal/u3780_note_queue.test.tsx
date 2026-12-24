import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { mountSwitcher, openSwitcher, field, switcherKey, rows, typeQuery } from "../switcher/switcherFixture";
import { callsTo } from "./paneHarness";

afterEach(cleanup);

const base64 = (text: string): string => btoa(text);

const pick = async (name: string) => {
  openSwitcher();
  await typeQuery(name);
  await waitFor(() => expect(rows()).toEqual([expect.stringMatching(new RegExp(`^${name}\\b`))]));
  switcherKey("Enter", {}, field()!);
};

it("b3563a_direct_input_needs_only_terminal_focus", async () => {
  const { app, connected, emulators } = await mountSwitcher();
  const type = (id: string, text: string) => emulators.made.get(id)?.type(new TextEncoder().encode(text));

  fireEvent.click(document.querySelector('[role="treeitem"][data-id="ann"]')!);
  await waitFor(() => expect(document.querySelector('.pane-screen [data-terminal="t-ann"]')).not.toBeNull());
  document.querySelector<HTMLElement>('.pane-screen [data-terminal="t-ann"]')!.focus();
  type("t-ann", "x");
  await waitFor(() => expect(callsTo(app, "terminal.write")).toEqual([{ id: "t-ann", data: base64("x") }]));

  await pick("Dee");
  await waitFor(() => expect(connected.rail.selected()).toBe("dee"));
  await waitFor(() => expect(document.activeElement?.closest(".pane-screen")?.querySelector('[data-terminal="t-dee"]')).not.toBeNull());
  type("t-dee", "y");
  await waitFor(() => expect(callsTo(app, "terminal.write")).toHaveLength(2));

  await pick("Ann");
  await waitFor(() => expect(connected.rail.selected()).toBe("ann"));
  await waitFor(() => expect(document.activeElement?.closest(".pane-screen")?.querySelector('[data-terminal="t-ann"]')).not.toBeNull());
  expect(switcherKey("Enter", { metaKey: true }, document.activeElement!).defaultPrevented).toBe(false);
  type("t-ann", "z");

  await waitFor(() => expect(callsTo(app, "terminal.write")).toEqual([
    { id: "t-ann", data: base64("x") }, { id: "t-dee", data: base64("y") }, { id: "t-ann", data: base64("z") },
  ]));
  expect(screen.queryByRole("button", { name: /control/i })).toBeNull();
});
