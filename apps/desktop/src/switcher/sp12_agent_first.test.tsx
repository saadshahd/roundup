import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it, vi } from "vitest";
import { flush } from "solid-js";
import { makeEventListener } from "@solid-primitives/event-listener";
import { storageIdle } from "../state/storage";
import { field, mountSwitcher, openSwitcher, rows, switcherKey, typeQuery } from "./switcherFixture";

afterEach(async () => { cleanup(); await storageIdle(); localStorage.clear(); });

const dialog = () => document.querySelector("[role=dialog]");

const list = () => document.querySelector(".app-combobox");

const opened = async () => {
  const mounted = await mountSwitcher("ann");

  openSwitcher();
  await waitFor(() => expect(document.activeElement).toBe(field()));

  return mounted;
};

const highlightDee = async () => {
  await typeQuery("dee");
  await waitFor(() => expect(rows()).toEqual(["Dee ops"]));
};

it("sp12_the_agent_and_its_keys_come_before_the_switchers_closing_work", async () => {
  const { connected } = await opened();

  await highlightDee();

  const query = field();
  const reachedSwitcher = vi.fn();

  if (!query) throw new Error("the Switcher field is not shown");
  makeEventListener(query, "keydown", reachedSwitcher);
  switcherKey("Enter");
  expect(reachedSwitcher).toHaveBeenCalledOnce();

  const pane = document.querySelector(".pane");
  const reachedPane = vi.fn((event: Event) => event.defaultPrevented);

  if (!pane) throw new Error("the pane is not shown");
  makeEventListener(pane, "keydown", reachedPane);

  expect(connected.rail.selected()).toBe("dee");
  expect(dialog()).toBeNull();
  expect(list()).not.toBeNull();

  for (const key of ["a", "Escape"]) switcherKey(key);

  expect(reachedPane.mock.results.map(result => result.value)).toEqual([false, false]);
  expect(reachedSwitcher).toHaveBeenCalledOnce();

  await waitFor(() => expect(list()).toBeNull());
  expect(document.activeElement?.closest(".pane-screen")).not.toBeNull();
  expect(connected.rail.selected()).toBe("dee");
});

it("sp12_a_terminal_and_its_keys_come_before_the_switchers_closing_work", async () => {
  const { connected } = await opened();

  await typeQuery("build");
  await waitFor(() => expect(rows()).toEqual(["build shell ops"]));
  switcherKey("Enter");

  const bubble = document.querySelector('[data-bubble="7"] .bubble-body');

  expect(connected.rail.selected()).toBe("ops");
  expect(dialog()).toBeNull();
  expect(list()).not.toBeNull();
  expect(bubble?.contains(document.activeElement)).toBe(true);
  expect(switcherKey("a").defaultPrevented).toBe(false);

  await waitFor(() => expect(list()).toBeNull());
  expect(bubble?.contains(document.activeElement)).toBe(true);
});

it("sp13_the_app_behind_the_open_switcher_takes_no_focus_and_no_press", async () => {
  const { connected } = await opened();
  const row = document.querySelector<HTMLElement>('[role="tree"] [tabindex="0"]');

  expect(screen.getByRole("dialog").getAttribute("aria-modal")).toBe("true");

  for (const shiftKey of [false, true]) {
    expect(switcherKey("Tab", { shiftKey }).defaultPrevented).toBe(true);
    expect(dialog()?.contains(document.activeElement)).toBe(true);
  }

  field()?.focus();
  row?.focus();
  flush();
  expect(document.activeElement).toBe(field());

  const backdrop = dialog()?.previousElementSibling;

  if (!backdrop) throw new Error("nothing covers the App");
  fireEvent.pointerDown(backdrop);
  fireEvent.mouseDown(backdrop);
  fireEvent.pointerUp(backdrop);
  fireEvent.click(backdrop);
  await waitFor(() => expect(dialog()).toBeNull());
  expect(connected.rail.selected()).toBe("ann");
});
