import { createEffect, createSignal, type Accessor } from "solid-js";
import { debounce } from "@solid-primitives/scheduled";
import type { PlacedPart } from "@contracts/ask/PlacedPart";
import type { SendParams } from "@contracts/ask/SendParams";
import type { Project } from "../app/seam";
import { copy } from "./copy";

export const PAUSE_MS = 600;

export const createProjectPick = (from: {
  place(text: string): Promise<readonly PlacedPart[]>;
  projects: Accessor<readonly Project[]>;
  text: Accessor<string>;
  named: Accessor<boolean>;
  active: Accessor<string>;
}) => {
  const [placed, setPlaced] = createSignal<{ text: string; parts: readonly PlacedPart[] } | null>(null);
  const shown = () => from.projects().length >= 2 && !from.named();
  let inflight = false;
  let later: string | null = null;

  const run = (value: string): void => {
    if (inflight) {
      later = value;

      return;
    }

    inflight = true;
    from.place(value).then(parts => setPlaced({ text: value, parts }), () => undefined).finally(() => {
      inflight = false;
      const next = later;
      later = null;

      if (next !== null && next === from.text() && next !== placed()?.text) run(next);
    });
  };

  const pause = debounce((value: string) => {
    if (value === from.text() && value !== placed()?.text && shown()) run(value);
  }, PAUSE_MS);

  createEffect(() => {
    const value = from.text();

    return { value, arm: value.trim() !== "" && shown() };
  }, ({ value, arm }) => {
    if (arm) pause(value);
  });

  const current = () => (placed()?.text === from.text() ? placed()!.parts : null);

  const names = (): string[] => {
    if (!shown() || from.text().trim() === "") return [];
    const parts = current();

    return parts ? [...new Set(parts.map(part => ("project" in part.placement && part.placement.project) || from.active()))] : [from.active()];
  };

  return {
    label: (): string => names().join(copy.askPickSeparator),
    request: (): Pick<SendParams, "parts"> => {
      const parts = current();

      return parts ? { parts: [...parts] } : {};
    },
    clear: (): void => { setPlaced(null); },
  };
};
