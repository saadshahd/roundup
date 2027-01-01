import { cleanup, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it, vi } from "vitest";
import { isDoor } from "../state/doorNode";
import { storageIdle } from "../state/storage";
import { field, mountSwitcher, openSwitcher, rows, switcherKey, typeQuery } from "./switcherFixture";

afterEach(async () => { cleanup(); await storageIdle(); localStorage.clear(); });

it("gt64_the_chosen_agents_terminal_is_shown_before_the_switcher_closes", async () => {
  const { connected, emulators } = await mountSwitcher("dee");
  const dee = connected.rail.nodes.find(node => node.id === "dee");

  const terminal = await waitFor(() => {
    const made = emulators.made.get((dee && isDoor(dee) && dee.terminal_id) || "");

    if (!made?.host) throw new Error("the Terminal is not shown");

    return made;
  });

  connected.rail.select("ann");
  flush();
  openSwitcher();
  await waitFor(() => expect(document.activeElement).toBe(field()));
  await typeQuery("dee");
  await waitFor(() => expect(rows()).toEqual(["Dee ops"]));

  const show = terminal.show;
  const switcherAtShow: boolean[] = [];

  terminal.show = (...args) => {
    switcherAtShow.push(document.querySelector("[role=dialog]") !== null);

    return show(...args);
  };

  switcherKey("Enter");

  expect(switcherAtShow[0]).toBe(true);
  expect(document.querySelector("[role=dialog]")).toBeNull();
});

it("gt64_a_selected_agents_terminal_takes_the_centre_in_the_same_turn_and_once", async () => {
  const { connected, emulators } = await mountSwitcher("dee");

  const madeFor = (name: string) => {
    const node = connected.rail.nodes.find(candidate => candidate.id === name);

    return emulators.made.get((node && isDoor(node) && node.terminal_id) || "");
  };

  await waitFor(() => expect(madeFor("dee")?.host).toBeTruthy());
  connected.rail.select("ann");
  flush();
  await waitFor(() => expect(madeFor("ann")?.host).toBeTruthy());

  const dee = madeFor("dee");

  if (!dee) throw new Error("the Terminal was shown");

  const show = vi.spyOn(dee, "show");

  connected.rail.select("dee");
  expect(show).toHaveBeenCalledTimes(1);
  flush();
  expect(show).toHaveBeenCalledTimes(1);
});
