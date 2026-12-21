import { createSignal } from "solid-js";

/** What opens Send feedback with text already in it: a Feedback draft's text as the pane holds it (AF14) or an error line the user reports (AF5). */
export type Seed = { kind: "draft"; draft: string; text: string } | { kind: "error"; text: string };

const [requested, setRequested] = createSignal<{ seed: Seed } | null>(null);

export { requested };

/** Asks the dialog to open with `seed`; the dialog takes the request and clears it. */
export const requestFeedback = (seed: Seed): void => {
  setRequested({ seed });
};

/** Takes the pending request, so one request opens the dialog once. */
export const takeRequest = (): Seed | null => {
  const request = requested();

  if (request) setRequested(null);

  return request?.seed ?? null;
};
