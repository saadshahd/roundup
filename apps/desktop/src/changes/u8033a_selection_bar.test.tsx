import { fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { expect, it } from "vitest";
import type { FileComparison } from "@contracts/agent/FileComparison";
import { copy } from "./copy";
import { mountControl } from "./harness";
import { openChanges } from "./noteHarness";
import { at, comparison, content, counted, drawn, fresh, marks, moduleRow, press, setUpView, showing, text } from "./viewHarness";

setUpView();


const NEW = "pkg/src/new.ts";

const lines = (change: (line: number) => string) => Array.from({ length: 40 }, (_, index) => change(index + 1)).join("\n") + "\n";

const read = (path: string): FileComparison => comparison(path, { old: text("old", lines(line => `line ${line}`)), new: text("new", lines(line => line >= 6 && line <= 22 ? `line ${line} new` : `line ${line}`)) });

const open = async () => {
  const mounted = await mountControl(() => ({ files: [NEW, "mod/b.ts"].map(path => counted(path, 17, 17)).map(file => ({ ...file, blob: "one" })) }), fresh());

  mounted.app.handlers["agent.compareFile"] = ({ path }) => read(path);
  await openChanges();
  await screen.findByRole("region", { name: copy.changes });
  fireEvent.click(await waitFor(() => moduleRow("pkg")));
  await showing(NEW);
  await drawn(NEW);

  return mounted;
};

const select = async () => { press("]"); await marks(at("old", 6)); };

const bar = () => screen.queryByRole("dialog", { name: copy.selectionBar });

it("u8033a_the_selection_bar_holds_only_the_note", async () => {
  await open();

  await select();
  await screen.findByRole("button", { name: copy.noteOn.lines });
  expect(screen.queryByRole("form", { name: copy.lineNote })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: copy.noteOn.lines }));
  expect(await screen.findByRole("form", { name: copy.lineNote })).toBeTruthy();
});

it("u8033a_the_bar_shows_only_while_lines_are_selected", async () => {
  await open();

  expect(screen.queryByRole("button", { name: copy.noteOn.lines })).toBeNull();
  await select();
  await screen.findByRole("button", { name: copy.noteOn.lines });
  fireEvent.keyDown(content(NEW) ?? document.body, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("button", { name: copy.noteOn.lines })).toBeNull());
  expect(bar()).toBeNull();
  expect(screen.queryByRole("region", { name: copy.changes })).toBeTruthy();
});
