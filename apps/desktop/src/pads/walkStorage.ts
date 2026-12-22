import * as v from "valibot";
import { storageSchema, storedValue } from "../state/storage";

const schema = storageSchema("roundup:walk", v.record(v.string(), v.number()));

export const walkStorage = (path: string) => storedValue(`roundup:walk:${path}`, schema);
