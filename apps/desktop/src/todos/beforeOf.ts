import type { TodoRow } from "@contracts/todo/TodoRow";
import { durationMs, easingOut } from "../ui/reorderMotion";

export const slideOf = (): KeyframeAnimationOptions => {
  return { duration: durationMs("--duration-todo"), easing: easingOut() };
};

export const beforeOf = (all: readonly TodoRow[], listIds: readonly number[], id: number, to: number): number | null => {
  const others = listIds.filter((other) => other !== id);
  const next = others[to];

  if (next !== undefined) return next;

  const last = others.at(-1);
  const rest = all.filter((todo) => todo.id !== id);

  return (last === undefined ? undefined : rest[rest.findIndex((todo) => todo.id === last) + 1])?.id ?? null;
};
