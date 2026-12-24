import { describe, expect, it } from "vitest";
import { parseLog, table, value } from "../src/value.ts";

const log = [
  "2026-12-18T10:00:00Z stopJudge rules=asks provider=asks",
  "2026-12-18T10:01:00Z stopJudge rules=reports provider=reports",
  "2026-12-18T10:02:00Z stopJudge rules=reports provider=asks",
  "2026-12-18T10:03:00Z stopJudge rules=late provider=middle",
  "2026-12-18T10:04:00Z permissionAdvice rules=agent=3 tool=Bash input=00aa answer=allow provider=approve yes=0.9 confidence=0.9",
  "2026-12-18T10:05:00Z permissionAdvice rules=agent=3 tool=Bash input=00bb answer=deny provider=approve yes=0.85 confidence=0.85",
  "2026-12-18T10:06:00Z permissionAdvice rules=agent=3 tool=Edit input=00cc answer=allow provider=unsure yes=0.6 confidence=0.6",
  "2026-12-18T10:07:00Z permissionAdvice rules=agent=3 tool=Edit input=00dd answer=allow provider=late",
  "2026-12-18T10:08:00Z placement rules=x provider=y",
].join("\n");

describe("ED17 the value report reads decide.log per decision point", () => {
  it("ed17_the_stop_judge_agrees_with_the_built_in_against_its_base_rate", () => {
    const [stop] = value(parseLog(log));
    expect(stop).toMatchObject({ point: "stopJudge", lines: 4, unread: 0.25 });
    expect(stop?.agreement).toBeCloseTo(2 / 3);
    expect(stop?.baseRate).toBeCloseTo(2 / 3);
  });

  it("ed17_an_unsure_stop_with_its_score_counts_as_unread", () => {
    const [stop] = value(
      parseLog(
        `${log}\n2026-12-18T10:09:00Z stopJudge rules=asks provider=middle confidence=0.45`,
      ),
    );

    expect(stop).toMatchObject({ lines: 5, unread: 0.4 });
    expect(stop?.agreement).toBeCloseTo(2 / 3);
  });

  it("ed17_permission_advice_agrees_with_the_users_answer_against_its_base_rate", () => {
    const [, advice] = value(parseLog(log));
    expect(advice).toMatchObject({
      point: "permissionAdvice",
      lines: 4,
      agreement: 0.5,
      baseRate: 0.75,
      unread: 0.5,
      wrongApproval: 0.5,
    });
    expect(advice?.brier).toBeCloseTo((0.01 + 0.7225 + 0.16) / 3);
    expect(advice?.baseBrier).toBeCloseTo((1 / 9 + 4 / 9 + 1 / 9) / 3);
  });

  it("ed17_the_table_shows_rates_and_no_line_text", () => {
    const shown = table(value(parseLog(log)));
    expect(shown).toContain("67%");
    expect(shown).not.toContain("input=");
    expect(shown).not.toContain("placement");
  });
});
