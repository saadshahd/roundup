import { readFileSync } from "node:fs";
import { parseLog, table, value } from "./value.ts";

const lines = process.argv
  .slice(2)
  .flatMap((path) => parseLog(readFileSync(path, "utf8")));

process.stdout.write(`${table(value(lines))}\n`);
