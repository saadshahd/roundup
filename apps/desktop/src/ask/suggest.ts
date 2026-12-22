import { createEffect, createMemo, createSignal, flush, untrack, type Accessor } from "solid-js";

export const createSuggestions = (input: {
  text: Accessor<string>;
  over: Accessor<boolean>;
  lines: Accessor<readonly string[]>;
  guess: () => Promise<string | null>;
  typing: Accessor<unknown>;
  caret: Accessor<number>;
  setText: (value: string) => void;
  setCaret: (value: number) => void;
  field: () => HTMLTextAreaElement | undefined;
  retain: () => void;
}) => {
  const [guess, setGuess] = createSignal<string | null>(null);
  let turn = 0;

  createEffect(createMemo(input.over), open => {
    const mine = ++turn;

    setGuess(null);

    if (open && untrack(input.text) === "") void input.guess().then(line => { if (mine === turn && untrack(input.text) === "") setGuess(line); });
  });

  const ghost = createMemo(() => {
    const typed = input.text();

    if (typed === "" || typed.includes("\n") || input.typing() !== null || input.caret() !== typed.length) return "";

    const start = typed.toLowerCase();
    const found = input.lines().map(text => text.split("\n")[0] ?? "").find(line => line.length > typed.length && line.toLowerCase().startsWith(start));

    return found?.slice(typed.length) ?? "";
  });

  const shown = () => input.text() === "" ? guess() : null;

  const takeTab = (event: KeyboardEvent, listOpen: boolean): boolean => {
    if (event.key !== "Tab" || event.shiftKey || event.isComposing || listOpen) return false;

    const value = shown() ?? (ghost() === "" ? null : input.text() + ghost());

    if (value === null) return true;

    event.preventDefault();
    input.setText(value);
    flush();
    input.field()?.focus({ preventScroll: true });
    input.field()?.setSelectionRange(value.length, value.length);
    input.setCaret(value.length);
    input.retain();

    return true;
  };

  return { ghost, shown, dropGuess: () => setGuess(null), takeTab };
};
