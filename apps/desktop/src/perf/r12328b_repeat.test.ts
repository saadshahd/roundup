import { expect, it } from "vitest";
import { SAME_COMMIT_HIGHEST, judgeStart, repeatStart } from "./startMeasure";
import type { StartPair, StartReadings } from "./startMeasure";

const readings = (rail: number, pad: number, todo: number, changes: number): StartReadings => ({ firstRailRowMs: [rail], clickToLayoutMs: { pad: [pad], todo: [todo], changes: [changes] } });

const pair = (head: StartReadings): StartPair => ({ base: readings(800, 100, 100, 100), head });

it("r12328b_an_over_limit_stage_fails_only_when_fresh_starts_confirm_it", () => {
  const high = (ms: number) => ms * SAME_COMMIT_HIGHEST;
  const same = pair(readings(high(800), high(100), high(100), high(100)));
  const slowed = pair(readings(800, 100, 100, 130));
  const fresh = (head: number) => ({ changes: pair(readings(800, 100, 100, head)) });

  expect(judgeStart(same).exit).toBe(0);
  expect(judgeStart(same).unconfirmed).toEqual([]);

  const first = judgeStart(slowed);

  expect(first.unconfirmed).toEqual(["changes"]);
  expect(first.exit).toBe(1);
  expect(judgeStart(slowed, fresh(130)).exit).toBe(1);

  const passed = judgeStart(slowed, fresh(105));

  expect(passed.exit).toBe(0);
  expect(passed.unconfirmed).toEqual([]);
  expect(passed.repeated).toHaveLength(1);
  expect(passed.diagnostic.some(line => line.startsWith("changes p95"))).toBe(true);
  expect(judgeStart(pair({ ...slowed.head, clickToLayoutMs: { pad: [100], todo: [], changes: [130] } }), fresh(105)).exit).toBe(2);
});

it("r12328d_every_over_limit_stage_repeats_in_one_pass_of_20_starts_a_side", async () => {
  const stages = ["firstRailRow", "pad", "todo", "changes"] as const;
  const passes: number[] = [];

  const repeats = await repeatStart(stages, async loads => {
    passes.push(loads);

    return pair(readings(900, 130, 130, 130));
  });

  expect(passes).toEqual([20]);
  expect(judgeStart(pair(readings(900, 130, 130, 130)), repeats).repeated.map(({ stage }) => stage)).toEqual([...stages]);
});
