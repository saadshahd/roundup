import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { readFileSync } from "node:fs";
import { afterEach, expect, it, vi } from "vitest";
import { Combobox } from "./Combobox";

afterEach(cleanup);

const choices = [
  { value: "a", label: "First" },
  { value: "b", label: "Second" },
  { value: "c", label: "Third" },
];

const mountChoices = () => {
  const highlights: (string | null)[] = [];
  const onSelect = vi.fn();

  render(() => {
    const [highlight, setHighlight] = createSignal<string | null>(null);
    const [query, setQuery] = createSignal("");

    return (
      <>
        <button type="button">Elsewhere</button>
        <Combobox.Root
          items={choices}
          highlightedValue={highlight()}
          onHighlightChange={(value) => {
            highlights.push(value);
            setHighlight(value);
          }}
          inputValue={query()}
          onInput={setQuery}
          onSelect={onSelect}
          onDismiss={() => {}}
          label="Model"
          placeholder="Model"
          empty="No match"
          row={(item) => item.label}
        />
      </>
    );
  });

  return {
    highlights,
    onSelect,
    input: screen.getByRole<HTMLInputElement>("combobox", { name: "Model" }),
  };
};

it("combobox_home_and_end_move_the_highlight_to_the_first_and_last_choice", () => {
  const { highlights, input } = mountChoices();
  input.focus();

  expect(fireEvent.keyDown(input, { key: "End" })).toBe(false);
  expect(highlights.at(-1)).toBe("c");

  expect(fireEvent.keyDown(input, { key: "Home" })).toBe(false);
  expect(highlights.at(-1)).toBe("a");

  expect(fireEvent.keyDown(input, { key: "End", ctrlKey: true })).toBe(true);
  expect(highlights.at(-1)).toBe("a");
});

it("combobox_a_pick_returns_focus_to_the_input", async () => {
  const { onSelect, input } = mountChoices();
  const elsewhere = screen.getByRole("button", { name: "Elsewhere" });
  elsewhere.focus();
  expect(document.activeElement).toBe(elsewhere);

  fireEvent.click(await screen.findByText("Second"));

  expect(onSelect.mock.calls).toEqual([["b"]]);
  await waitFor(() => expect(document.activeElement).toBe(input));
});

it("u9864a_mount_and_unmount_in_one_turn_with_a_highlighted_row_does_not_overflow", () => {
  const view = render(() => (
    <Combobox.Root
      items={choices}
      highlightedValue="b"
      onHighlightChange={() => {}}
      inputValue=""
      onInput={() => {}}
      onSelect={() => {}}
      onDismiss={() => {}}
      label="Model"
      placeholder="Model"
      empty="No match"
      row={(item) => item.label}
    />
  ));

  expect(() => view.unmount()).not.toThrow();
});

it("choice_picker_is_never_fixed_to_the_width_of_its_trigger", () => {
  const sheet = readFileSync(`${import.meta.dirname}/Combobox.css`, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  const rule = sheet.match(/\.app-popover\.choice-picker\s*\{([^}]*)\}/)?.[1] ?? "";

  // A quiet trigger is as narrow as its caption; a popup of that width wraps every Agent name.
  expect(rule).not.toMatch(/(^|[\s;])width:\s*var\(--anchor-width\)/);
  expect(rule).toMatch(/min-width:\s*var\(--anchor-width\)/);
});
