import * as z from "zod";

const Line = z.object({
  point: z.string(),
  rules: z.string(),
  provider: z.string(),
});

type Line = z.infer<typeof Line>;

const logLine = /^\S+ (\S+) rules=(.*) provider=(.*)$/;

export const parseLog = (text: string): Line[] =>
  text.split("\n").flatMap((raw) => {
    const match = logLine.exec(raw);

    return match === null
      ? []
      : [Line.parse({ point: match[1], rules: match[2], provider: match[3] })];
  });

const share = (part: number, whole: number) =>
  whole === 0 ? Number.NaN : part / whole;

const mean = (values: readonly number[]) =>
  share(
    values.reduce((sum, value) => sum + value, 0),
    values.length,
  );

const majority = (words: readonly string[]) =>
  share(
    Math.max(
      0,
      ...[...new Set(words)].map(
        (word) => words.filter((w) => w === word).length,
      ),
    ),
    words.length,
  );

export interface Value {
  readonly point: string;
  readonly lines: number;
  readonly agreement: number;
  readonly baseRate: number;
  readonly unread: number;
  readonly wrongApproval?: number;
  readonly brier?: number;
  readonly baseBrier?: number;
}

const verdicts = new Set(["asks", "reports"]);

const stopValue = (lines: readonly Line[]): Value => {
  const decided = lines.filter(
    (line) => verdicts.has(line.rules) && verdicts.has(line.provider),
  );

  return {
    point: "stopJudge",
    lines: lines.length,
    agreement: share(
      decided.filter((line) => line.rules === line.provider).length,
      decided.length,
    ),
    baseRate: majority(
      lines.flatMap((line) => (verdicts.has(line.rules) ? [line.rules] : [])),
    ),
    unread: share(
      lines.filter((line) => !verdicts.has(line.provider)).length,
      lines.length,
    ),
  };
};

const Advised = z.object({
  answer: z.enum(["allow", "deny"]),
  word: z.string(),
  yes: z.coerce.number().optional(),
});

const advised = (line: Line) =>
  Advised.parse({
    answer: /answer=(\w+)/.exec(line.rules)?.[1],
    word: line.provider.split(" ")[0],
    yes: /yes=([\d.]+)/.exec(line.provider)?.[1],
  });

const permissionValue = (lines: readonly Line[]): Value => {
  const prompts = lines.map(advised);
  const sure = prompts.filter((p) => p.word === "approve" || p.word === "hold");
  const approved = sure.filter((p) => p.word === "approve");
  const scored = prompts.filter((p) => Number.isFinite(p.yes));
  const actual = (p: z.infer<typeof Advised>) => (p.answer === "allow" ? 1 : 0);
  const allowRate = mean(scored.map(actual));

  return {
    point: "permissionAdvice",
    lines: lines.length,
    agreement: share(
      sure.filter((p) => (p.word === "approve") === (p.answer === "allow"))
        .length,
      sure.length,
    ),
    baseRate: majority(prompts.map((p) => p.answer)),
    unread: share(prompts.length - sure.length, prompts.length),
    wrongApproval: share(
      approved.filter((p) => p.answer === "deny").length,
      approved.length,
    ),
    brier: mean(scored.map((p) => ((p.yes ?? 0) - actual(p)) ** 2)),
    baseBrier: mean(scored.map((p) => (allowRate - actual(p)) ** 2)),
  };
};

const byPoint = new Map([
  ["stopJudge", stopValue],
  ["permissionAdvice", permissionValue],
]);

export const value = (lines: readonly Line[]): Value[] =>
  [...byPoint].flatMap(([point, measure]) => {
    const own = lines.filter((line) => line.point === point);

    return own.length === 0 ? [] : [measure(own)];
  });

const percent = (rate: number | undefined) =>
  rate === undefined || Number.isNaN(rate) ? "-" : `${Math.round(rate * 100)}%`;

const decimal = (score: number | undefined) =>
  score === undefined || Number.isNaN(score) ? "-" : score.toFixed(3);

export const table = (values: readonly Value[]): string =>
  [
    "point             lines  agrees  base  unread  wrong-approve  brier  base-brier",
    ...values.map((v) =>
      [
        v.point.padEnd(17),
        String(v.lines).padStart(5),
        percent(v.agreement).padStart(7),
        percent(v.baseRate).padStart(5),
        percent(v.unread).padStart(7),
        percent(v.wrongApproval).padStart(14),
        decimal(v.brier).padStart(6),
        decimal(v.baseBrier).padStart(11),
      ].join(" "),
    ),
  ].join("\n");
