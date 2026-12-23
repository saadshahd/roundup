import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { errorsOnAddedLines, reportErrors } from "./added-lines.mjs";

const oxlint = resolve(fileURLToPath(new URL("../../", import.meta.url)), "node_modules/.bin/oxlint");

const files = process.argv.slice(2);

function run(command, args, statuses) {
  const result = spawnSync(command, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });

  if (result.error) throw result.error;

  if (!statuses.includes(result.status)) {
    process.stderr.write(`${command} exited ${result.status}\n${result.stdout}${result.stderr}`);
    process.exit(1);
  }

  return result;
}

run(oxlint, ["--fix", "--no-error-on-unmatched-pattern", "--", ...files], [0, 1]);

const linted = run(oxlint, ["--no-error-on-unmatched-pattern", "-f", "json", "--", ...files], [0, 1]);

const diff = run("git", ["diff", "HEAD", "--relative", "-M", "-U0", "--no-color", "--no-ext-diff"], [0]);

const failures = errorsOnAddedLines(JSON.parse(linted.stdout).diagnostics, diff.stdout);

reportErrors(failures);

process.exit(failures.length ? 1 : 0);
