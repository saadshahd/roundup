import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { fake } from "@saadshahd/really";
import { expect, it } from "vitest";
import type { Dollar, Hook } from "../src/index.ts";
import { stopAsks } from "../src/stop.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

it("ed11a_a_built_extension_answers_the_daemons_frame_for_a_stop_with_no_question_sentence", async () => {
  execFileSync(
    join(root, "node_modules/.bin/esbuild"),
    ["src/index.ts", "--bundle", "--minify", "--keep-names", "--platform=node", "--format=esm", "--outfile=dist/index.js", "--log-level=error"],
    { cwd: root },
  );

  const frame = JSON.parse(
    readFileSync(join(root, "test/frames/stop-no-question-sentence.json"), "utf8"),
  );

  const { closing } = JSON.parse(frame.state);
  const input = { text: closing };

  const home = mkdtempSync(join(tmpdir(), "ed11a-"));
  const recordings = join(home, ".really", "roundup", "recordings");
  mkdirSync(recordings, { recursive: true });
  const id = "typesafe/jev-latest";

  const key = createHash("sha256")
    .update([id, JSON.stringify(stopAsks.questions), JSON.stringify(input)].join("\n"))
    .digest("hex")
    .slice(0, 32);

  const answer = await fake("stop", () => ({ asks: 0.04 }))(stopAsks, input);
  writeFileSync(
    join(recordings, "typesafe__jev-latest.jsonl"),
    `${JSON.stringify({ key, answer: { ...answer, model: id } })}\n`,
  );

  const before = process.env.HOME;
  process.env.HOME = home;

  try {
    const { register } = await import(join(root, "dist/index.js"));
    const hooks: Hook[] = [];
    register((_event: "decide", found: Hook) => hooks.push(found));
    const secrets = { apiKey: "k", headers: {} };

    const dollar: Dollar = {
      settings: {
        get: async () => ({ model: id }),
        secret: async ({ name }) => secrets[name],
      },
    };

    expect(await hooks[0]?.(dollar, frame)).toEqual([
      { kind: "yesNo", id: "asks", yes: 0.04, confidence: 0.04 },
    ]);
  } finally {
    process.env.HOME = before;
  }
});
