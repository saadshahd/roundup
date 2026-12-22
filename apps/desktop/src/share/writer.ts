import type { Actor } from "@contracts/Actor";
import { copy } from "./copy";

export const writerLine = (actor: Actor, options: { own?: boolean } = {}): string => {
  if (options.own) return copy.joined(copy.writer(actor.id), copy.editedNow);

  return actor.parent === null ? copy.writer(actor.id) : `${copy.writer(actor.id)} ${copy.via(actor.parent)}`;
};
