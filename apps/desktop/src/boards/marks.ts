import type { RailNode } from "@contracts/agent/RailNode";
import { actorColours } from "./excalidraw";
import type { BoardSession } from "./session";

const PRESENT_MS = 30_000;

export const presenceOf = (
  present: ReturnType<BoardSession["present"]>,
  agents: readonly RailNode[],
) => {
  const ids = new Set(
    present
      .filter(
        (entry) =>
          entry.actor.kind === "agent" &&
          (entry.age_ms <= PRESENT_MS || entry.acting),
      )
      .map((entry) => entry.actor.id),
  );

  return {
    here: agents.filter((node) => ids.has(node.id)),
    away: agents.filter((node) => !ids.has(node.id)),
  };
};

export const highlightMarks = (
  session: BoardSession,
  agents: readonly RailNode[],
  nameOf: (id: string) => string,
) => {
  const known = new Set(session.items().map((item) => item.id));

  const colours = actorColours(
    document.documentElement,
    agents.map((node) => node.id),
  );

  return session.answering().flatMap((actor) => {
    const ids = actor.holding.filter((id) => known.has(id));

    return ids.length === 0
      ? []
      : [
          {
            actor: actor.actor.id,
            name: nameOf(actor.actor.id),
            colour: colours.get(actor.actor.id) ?? "",
            ids,
          },
        ];
  });
};
