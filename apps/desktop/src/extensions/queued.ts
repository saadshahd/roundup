import type { Panel } from "@contracts/extension/Panel";
import type { Element } from "@contracts/extension/Element";
import { createEffect, createSignal, untrack } from "solid-js";

export const createQueuedPress = (render: () => string | undefined, read: () => object | undefined, spent: () => boolean, run: (id: string) => void) => {
  const [queued, setQueued] = createSignal<string>();
  let edit: string | undefined;
  let answered = true;
  const pending = () => spent() && edit === render();

  createEffect(() => ({ render: render(), read: read() }), ({ render: now }) => {
    const id = untrack(queued);

    if (id === undefined || (now === edit && !answered)) return;

    setQueued(undefined);

    if (now !== edit) run(id);
  });

  return { edited: () => { edit = render(); answered = false; }, answer: () => { answered = true; }, pending, drop: () => { setQueued(undefined); }, later: (id: string) => { if (pending()) setQueued(id); } };
};

type Button = Extract<Element, { kind: "button" }>;

export const withLiveButton = <Drawn extends { panel: Panel }>(drawn: Drawn | undefined, id: string, run: (button: Button, drawn: Drawn) => void): void => {
  const element = drawn?.panel.elements[id];

  if (drawn && element?.kind === "button" && element.off !== true) run(element, drawn);
};
