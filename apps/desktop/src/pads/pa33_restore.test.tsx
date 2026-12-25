import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import type { Pad } from "@contracts/pad/Pad";
import { archivedOf, found, openArchive } from "./archiveFixture";
import { copy } from "./copy";
import { AGENT, padOf, RpcError } from "./padsFixture";

afterEach(cleanup);

const plain = (name: string, updated: number): Pad => ({ ...padOf(name, AGENT), updated_at: updated });

const row = (name: string) => found(document.querySelector<HTMLElement>(`[data-pad-archived="${name}"]`));

const meta = (name: string) => row(name).querySelector(".pads-row-meta")?.textContent;

const button = (name: string, label: string) => found(row(name).querySelector<HTMLElement>(`[aria-label="${label}"]`));

const unfold = async (label = "1 archived") => fireEvent.click(await screen.findByRole("button", { name: label }));

it("pa33_a_click_on_the_row_or_its_button_restores_once_and_opens_the_pad", async () => {
  const world = await openArchive([plain("live", 1)], [archivedOf("one"), archivedOf("two")]);

  await unfold("2 archived");
  fireEvent.click(button("one", "Restore"));
  await waitFor(() => expect(world.connected.padCentre.current()?.name).toBe("one"));
  expect(world.restored).toEqual(["op-one"]);

  fireEvent.click(found(row("two").querySelector(".pad-name")));
  await waitFor(() => expect(world.connected.padCentre.current()?.name).toBe("two"));
  expect(world.restored).toEqual(["op-one", "op-two"]);
  expect(document.querySelectorAll('[data-pad="one"]')).toHaveLength(0);
});

it("pa33_each_state_shows_its_second_line_and_button", async () => {
  const world = await openArchive([plain("live", 1)], [archivedOf("homed", { home: AGENT.id }), archivedOf("rooted")]);
  const original = found(world.app.handlers["pad.restore"]);
  let release: () => void = () => {};

  const gate = new Promise<void>(resolve => { release = resolve; });

  world.app.handlers["pad.restore"] = async params => {
    await gate;

    return original(params);
  };

  await unfold("2 archived");
  expect(button("homed", "Restore")).toBeDefined();

  fireEvent.click(button("homed", "Restore"));
  await waitFor(() => expect(meta("homed")).toBe(copy.restoring));
  expect(row("homed").querySelector("[data-busy-button]")?.getAttribute("aria-busy")).toBe("true");
  release();

  await waitFor(() => expect(meta("homed")).toBe(copy.restoredTo("auth-refactor")));
  expect(button("homed", "Put back")).not.toBeNull();
  expect(row("homed").getAttribute("data-fate")).toBe("restored");

  fireEvent.click(found(row("rooted").querySelector(".pad-name")));
  await waitFor(() => expect(meta("rooted")).toBe(copy.restoredTo(world.connected.project.name)));
  expect(button("rooted", "Put back")).not.toBeNull();
});

it("pa33_a_taken_name_and_a_failure_say_why_and_keep_restore", async () => {
  const world = await openArchive([plain("live", 1)], [archivedOf("one")]);

  await unfold();
  world.refuseWith(new RpcError(-32003, "Pad name is in use", { kind: "undo-pad-name", name: "one" }));
  fireEvent.click(button("one", "Restore"));
  await waitFor(() => expect(meta("one")).toBe(copy.nameTaken));
  expect(button("one", "Restore")).not.toBeNull();
  expect(row("one").querySelector(".pads-refused")).not.toBeNull();

  world.refuseWith(new RpcError(-32603, "boom"));
  fireEvent.click(button("one", "Restore"));
  await waitFor(() => expect(meta("one")).toBe(copy.notRestored));
  expect(button("one", "Restore")).not.toBeNull();
  expect(world.connected.padCentre.current()).toBeNull();

  world.refuseWith(null);
  fireEvent.click(button("one", "Restore"));
  await waitFor(() => expect(meta("one")).toBe(copy.restoredTo(world.connected.project.name)));
});

it("pa33_put_back_archives_the_pad_and_it_restores_again", async () => {
  const world = await openArchive([plain("live", 1)], [archivedOf("one")]);

  await unfold();
  fireEvent.click(button("one", "Restore"));
  await waitFor(() => expect(button("one", "Put back")).not.toBeNull());
  fireEvent.click(button("one", "Put back"));

  await waitFor(() => expect(document.querySelector('[data-pad-archived="one"][data-fate]')).toBeNull());
  expect(world.state.pads.some(pad => pad.name === "one")).toBe(false);
  expect(world.calls()).toContain("pad.delete");
  await screen.findByRole("button", { name: "1 archived" });
  const again = document.querySelector('[data-pad-archived="one"]') ?? (await unfold(), row("one"));

  fireEvent.click(found(again.querySelector<HTMLElement>('[aria-label="Restore"]')));
  await waitFor(() => expect(world.state.pads.some(pad => pad.name === "one")).toBe(true));
  expect(world.restored).toHaveLength(2);
});

it("pa33_a_restored_row_leaves_when_the_search_changes_or_the_fold_closes", async () => {
  const world = await openArchive([plain("live", 1)], [archivedOf("one"), archivedOf("two")]);

  await unfold("2 archived");
  fireEvent.click(button("one", "Restore"));
  await waitFor(() => expect(meta("one")).toBe(copy.restoredTo(world.connected.project.name)));
  fireEvent.input(screen.getByRole("searchbox"), { target: { value: "tw" } });
  await waitFor(() => expect(document.querySelector('[data-pad-archived="one"]')).toBeNull());
  expect(row("two")).not.toBeNull();
  fireEvent.input(screen.getByRole("searchbox"), { target: { value: "" } });
  await waitFor(() => expect(document.querySelector('[data-pad-archived="two"]')).not.toBeNull());
  fireEvent.click(button("two", "Restore"));
  await waitFor(() => expect(meta("two")).toBe(copy.restoredTo(world.connected.project.name)));
  fireEvent.click(screen.getByRole("button", { name: /archived/ }));

  await waitFor(() => expect(document.querySelector("[data-pad-archived]")).toBeNull());
  await waitFor(() => expect(document.querySelector('[data-pad="two"]')).not.toBeNull());
});

it("pa33_no_line_or_undo_follows_a_settle_clear_or_expiry", async () => {
  const world = await openArchive([plain("live", 1)], [archivedOf("one")]);

  world.app.emit({ actor: AGENT, name: "pad.deleted", data: { name: "x" } });
  await new Promise(resolve => setTimeout(resolve, 20));

  expect(document.querySelector("[data-pads-cleared]")).toBeNull();
  expect(world.calls()).not.toContain("pad.cleared");
});
