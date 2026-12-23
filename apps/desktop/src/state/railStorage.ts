import * as v from "valibot";
import { storageSchema, storedValue } from "./storage";

export type RailSection = "workstreams" | "modes" | "agents";

const layoutSchema = storageSchema("roundup:rail", v.object({
  selected: v.nullable(v.string()),
  collapsed: v.array(v.string()),
}));

type SavedLayout = v.InferOutput<typeof layoutSchema>;

export type RailStorage = {
  read(): SavedLayout | null;
  write(layout: SavedLayout): Promise<string | null>;
};

export const railStorage = (path: string): RailStorage => storedValue(`roundup:rail:${path}`, layoutSchema);

const dismissedSchema = storageSchema("roundup:dismissed", v.array(v.string()));

export const dismissalStorage = (path: string) => storedValue(`roundup:dismissed:${path}`, dismissedSchema);

const resumedSchema = storageSchema("roundup:resumed", v.record(v.string(), v.object({ attempt: v.nullable(v.string()), since: v.number() })));

export const resumptionStorage = (path: string) => storedValue(`roundup:resumed:${path}`, resumedSchema);

export type ResumptionStorage = Pick<ReturnType<typeof resumptionStorage>, "read" | "write">;
