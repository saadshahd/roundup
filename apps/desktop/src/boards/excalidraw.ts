import * as v from "valibot";
import type { BoardItem } from "@contracts/board/BoardItem";
import type { BoardOp } from "@contracts/board/BoardOp";

/** An Excalidraw element as the canvas hands it over: the fields the Board reads, and every other field kept as it is. */
const elementSchema = v.looseObject({
  id: v.string(),
  type: v.string(),
  version: v.number(),
  versionNonce: v.optional(v.number()),
  isDeleted: v.optional(v.boolean()),
  locked: v.optional(v.boolean()),
  x: v.number(),
  y: v.number(),
});

export type BoardElement = v.InferOutput<typeof elementSchema>;

/** Stored element JSON: an Agent may leave out any field, which Excalidraw's restore fills. */
const storedSchema = v.looseObject({});

const FORK_TOKENS = [
  "--fork-orange",
  "--fork-blue",
  "--fork-green",
  "--fork-amber",
  "--fork-violet",
] as const;

export const actorColours = (
  root: Element,
  agentIds: readonly string[],
): Map<string, string> => {
  const style = getComputedStyle(root);
  const text = style.getPropertyValue("--text").trim() || "#eeeeee";

  const palette = FORK_TOKENS.flatMap((token) => {
    const value = style.getPropertyValue(token).trim();

    return value ? [value] : [];
  });

  const fallback =
    palette.length > 0
      ? palette
      : ["#fc6a3e", "#4f97fc", "#3dd68c", "#ffca16", "#a78bfa"];

  const map = new Map<string, string>([["you", text]]);

  agentIds.forEach((id, index) => {
    map.set(id, fallback[index % fallback.length] ?? "#fc6a3e");
  });

  return map;
};

/** The element a Board item draws: its stored element, locked as its kept lock says, in its owner's colour when it names none. */
export const itemToElement = (item: BoardItem, colour: string) => {
  const parsed = v.safeParse(storedSchema, item.element);
  const stored = parsed.success ? parsed.output : {};

  return { strokeColor: colour, ...stored, id: item.id, locked: item.locked_by !== undefined };
};

export type ShownElement = ReturnType<typeof itemToElement>;

/** The element as the Board stores it: the kept lock lives in `locked_by`, never in the element. */
const storedElement = (element: BoardElement) => {
  const { locked: _locked, ...rest } = element;

  return rest;
};

/** Excalidraw bumps `version` and `versionNonce` with each change to an element. */
export const versionOf = (element: BoardElement): string =>
  `${element.version}:${String(element.versionNonce ?? "")}`;

export type DiffResult = {
  ops: BoardOp[];
  refusedBy: string | null;
};

const foreignHolder = (item: BoardItem, user: string): string | null => {
  const holder = item.locked_by?.id ?? null;

  return holder !== null && holder !== user ? holder : null;
};

const diffOne = (
  prior: BoardItem | undefined,
  element: BoardElement,
  user: string,
): DiffResult => {
  if (!prior) {
    return element.isDeleted
      ? { ops: [], refusedBy: null }
      : {
          ops: [
            {
              op: "add",
              item: { id: element.id, element: storedElement(element) },
            },
          ],
          refusedBy: null,
        };
  }

  const foreign = foreignHolder(prior, user);

  if (foreign !== null) return { ops: [], refusedBy: foreign };

  if (element.isDeleted)
    return { ops: [{ op: "delete", id: element.id }], refusedBy: null };

  const ops: BoardOp[] = [];
  const locked = Boolean(element.locked);
  const wasLocked = prior.locked_by !== undefined;

  if (locked && !wasLocked) ops.push({ op: "lock", id: element.id });

  if (!locked && wasLocked) ops.push({ op: "unlock", id: element.id });

  const before = v.safeParse(elementSchema, prior.element);

  if (!before.success || versionOf(before.output) !== versionOf(element)) ops.push({ op: "update", id: element.id, element: storedElement(element) });

  return { ops, refusedBy: null };
};

/** The ops for the elements the user changed; a Board item absent from `changed` stays as it is. */
export const diffElements = (
  items: readonly BoardItem[],
  changed: readonly BoardElement[],
  user: string,
): DiffResult => {
  const byId = new Map(items.map((item) => [item.id, item]));
  const ops: BoardOp[] = [];
  let refusedBy: string | null = null;

  for (const element of changed) {
    const step = diffOne(byId.get(element.id), element, user);

    ops.push(...step.ops);
    refusedBy ??= step.refusedBy;
  }

  return { ops, refusedBy };
};
