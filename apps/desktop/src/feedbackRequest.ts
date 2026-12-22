import { createSignal } from "solid-js";

export type Seed = { kind: "draft"; draft: string; text: string } | { kind: "error"; text: string };

const [requested, setRequested] = createSignal<{ seed: Seed } | null>(null);

export { requested };

export const requestFeedback = (seed: Seed): void => {
  setRequested({ seed });
};

export const takeRequest = (): Seed | null => {
  const request = requested();

  if (request) setRequested(null);

  return request?.seed ?? null;
};
