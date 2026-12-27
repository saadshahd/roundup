import { cleanup, waitFor } from "@solidjs/testing-library";
import { flush } from "solid-js";
import { afterEach, expect, it } from "vitest";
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
