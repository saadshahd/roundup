import { createSignal, type Accessor } from "solid-js";
import type { ActivationSource } from "../keys/registry";
import { holdThenCut } from "./viewHold";

type Creation = { kind: "todo" | "pad" | "terminal"; home: string };

export type ShelfRequest = (tab: "todos" | "pads") => void;

export type ProjectView = {
  creation: Accessor<Creation | null>;
  createIn: (kind: Creation["kind"], home: string) => void;
  finishCreation: () => void;
  padsRequest: Accessor<string | null>;
  padsOwner: Accessor<string | null>;
  showPadsOf: (agent: string, tab?: "todos") => void;
  padsTab: Accessor<"pads" | "todos">;
  finishPadsRequest: () => void;
  view: Accessor<string | null>;
  hasView: (view: string) => boolean;
  viewSource: () => ActivationSource;
  hideView: (view: string, source?: ActivationSource, options?: { cut?: boolean; after?: () => void }) => void;
  showView: (view: string | null, source?: ActivationSource) => void;
  madeSelected: Accessor<string | null>;
  selectMade: (id: string | null) => void;
};

export const createProjectView = (selected: Accessor<string | null>, openShelf: ShelfRequest = () => {}): ProjectView => {
  const [creation, setCreation] = createSignal<Creation | null>(null);
  const [padsRequest, setPadsRequest] = createSignal<string | null>(null);
  const [padsDestination, setPadsDestination] = createSignal<{ agent: string; selection: string | null; tab: "todos" } | null>(null);
  const [views, setViews] = createSignal<readonly string[]>([]);
  let viewSource: ActivationSource = "pointer";
  const [madeSelected, selectMade] = createSignal<string | null>(null);

  const createIn = (kind: Creation["kind"], home: string) => {
    setCreation({ kind, home });

    if (kind !== "terminal") openShelf(kind === "todo" ? "todos" : "pads");
  };

  const showPadsOf = (agent: string, tab: "todos" = "todos") => {
    setPadsDestination({ agent, selection: selected(), tab });
    setPadsRequest(agent);
    openShelf(tab);
  };

  const view = () => views().at(-1) ?? null;

  return {
    creation, createIn, finishCreation: () => setCreation(null),
    padsRequest, padsTab: () => padsDestination()?.tab ?? "todos", finishPadsRequest: () => setPadsRequest(null), showPadsOf,
    padsOwner: () => {
      const destination = padsDestination();

      return destination?.selection === selected() ? destination.agent : null;
    },
    view, hasView: name => views().includes(name),
    viewSource: () => viewSource,
    showView: (name, source = "pointer") => {
      viewSource = source;

      const apply = () => setViews(previous => name === null ? [] : previous.includes(name) ? previous : [...previous, name]);

      if (name === "changes" && !views().includes(name)) holdThenCut(apply);
      else apply();
    },
    hideView: (name, source = "pointer", { cut = true, after } = {}) => {
      viewSource = source;

      const apply = () => setViews(previous => previous.includes(name) ? previous.filter(value => value !== name) : previous);

      if (name === "changes" && cut && views().includes(name)) holdThenCut(apply, false, after);
      else { apply(); after?.(); }
    },
    madeSelected, selectMade,
  };
};
