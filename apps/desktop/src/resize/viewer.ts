import { untrack } from "solid-js";
import * as v from "valibot";
import { keptValue, storageSchema } from "../state/storage";

const finite = v.pipe(v.number(), v.finite());

const schema = storageSchema("roundup:viewer", v.object({
  rail: v.optional(v.fallback(finite, 348), 348),
  shelf: v.optional(v.fallback(finite, 320), 320),
  collapsed: v.optional(v.fallback(v.boolean(), false), false),
  frame: v.optional(v.fallback(v.object({
    maximised: v.optional(v.boolean(), true),
    open: v.optional(v.boolean()),
    tab: v.optional(v.fallback(v.picklist(["todos", "pads"]), "todos")),
  }), { maximised: true })),
  surfaces: v.optional(v.fallback(v.record(v.string(), v.boolean()), {}), {}),
  sections: v.optional(v.fallback(v.array(v.picklist(["workstreams", "modes", "agents"])), []), []),
  later: v.optional(v.fallback(v.boolean(), false), false),
}));

export type Viewer = v.InferOutput<typeof schema>;

const kept = keptValue("roundup:viewer", schema);

export const viewer = (): Viewer => kept.read() ?? v.parse(schema, {});

export const saveViewer = (patch: Partial<Viewer>): void => kept.write({ ...untrack(viewer), ...patch });
