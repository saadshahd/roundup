import { untrack } from "solid-js";
import * as v from "valibot";
import { keptValue, storageSchema } from "../state/storage";

const finite = v.pipe(v.number(), v.finite());

const schema = storageSchema("roundup:viewer", v.object({
  rail: v.optional(v.fallback(finite, 348), 348),
  shelf: v.optional(v.fallback(finite, 320), 320),
  collapsed: v.optional(v.fallback(v.boolean(), false), false),
  /** The Shelf's own choices; `open` missing means the caller's default, a tab that is neither tab means `todos`. */
  frame: v.optional(v.fallback(v.object({
    maximised: v.optional(v.boolean(), true),
    open: v.optional(v.boolean()),
    tab: v.optional(v.fallback(v.picklist(["todos", "pads"]), "todos")),
  }), { maximised: true })),
  /** Each Drawer surface's maximised choice by surface kind. */
  surfaces: v.optional(v.fallback(v.record(v.string(), v.boolean()), {}), {}),
  /** The Rail's collapsed head-groups. */
  sections: v.optional(v.fallback(v.array(v.picklist(["workstreams", "modes", "agents"])), []), []),
  later: v.optional(v.fallback(v.boolean(), false), false),
}));

export type Viewer = v.InferOutput<typeof schema>;

const kept = keptValue("roundup:viewer", schema);

/** U100, U389, U390, U370, U373, U4698a: the viewer state, stored once for the App, so every Project shows the same layout. */
export const viewer = (): Viewer => kept.read() ?? v.parse(schema, {});

/** Keeps part of the viewer state for every Project. */
export const saveViewer = (patch: Partial<Viewer>): void => kept.write({ ...untrack(viewer), ...patch });
