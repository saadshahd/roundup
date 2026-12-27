import { cleanup, fireEvent, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { AGENT, openShelf, padOf } from "../pads/padsFixture";
import { target } from "./u3789RowsHarness";

afterEach(cleanup);

const found = <T extends Element>(node: T | null): T => {
  if (!node) throw new Error("missing element");

  return node;
};

const glyphOf = (row: Element) => found(row.querySelector<HTMLElement>(".shelf-glyph"));

it("pa35_an_open_pad_icon_carries_the_accent_class", async () => {
  await openShelf([padOf("alpha", AGENT)], false, false, "/p");

  const row = () => found(document.querySelector<HTMLElement>('[data-pad="alpha"]'));

  expect(glyphOf(row()).classList.contains("glyph-accent")).toBe(false);
  fireEvent.click(row().querySelector<HTMLElement>(".pad-name") ?? row());
  await waitFor(() => expect(row().dataset.open).toBe("true"));
  expect(glyphOf(row()).classList.contains("glyph-accent")).toBe(true);
});

it("pa35_an_open_todo_icon_keeps_its_state_class_and_takes_no_accent", async () => {
  const { row } = await target("todo-shelf");
  const frame = found(row.closest<HTMLElement>(".shelf-row"));
  const tone = () => glyphOf(frame).querySelector(".glyph")?.getAttribute("data-tone");
  const closed = tone();

  expect(closed).toBeTruthy();
  fireEvent.click(found(frame.querySelector<HTMLButtonElement>(".todo-row-button")), { detail: 1 });
  await waitFor(() => expect(document.querySelector('.drawer[data-open="true"]')).not.toBeNull());
  expect(tone()).toBe(closed);
  expect(glyphOf(frame).classList.contains("glyph-accent")).toBe(false);
});
