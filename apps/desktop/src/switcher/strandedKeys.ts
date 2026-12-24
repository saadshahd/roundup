import type { registerKeys } from "../keys/registry";

type Deps = {
  panel: () => HTMLElement | undefined;
  recording: () => string | null;
  highlighted: () => string | null;
  step: (by: 1 | -1) => void;
  choose: (value: string | null) => void;
  focusInput: () => void;
};

export const strandedSwitcherKeys = (deps: Deps): Parameters<typeof registerKeys>[1] => [{
  chords: ["ArrowUp", "ArrowDown", "Enter"],
  when: event => event.target instanceof Node && !deps.panel()?.contains(event.target) && deps.recording() === null && !event.repeat && !event.isComposing && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey,
  run: event => {
    if (event.key === "Enter") return deps.choose(deps.highlighted());

    deps.step(event.key === "ArrowDown" ? 1 : -1);
    deps.focusInput();
  },
}];
