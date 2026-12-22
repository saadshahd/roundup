import * as v from "valibot";
import { ACTION_ROWS, CHORDS } from "./chords";
import type { ActionArg, ActionValue, ActionValues } from "./chords";
import type { RunParams } from "@contracts/action/RunParams";
import type { ProjectCalls } from "../app/seam";
import { copy } from "./copy";
import { captureEvery, leaderArmed, modalOpen, questionPending } from "./registry";
import type { CapturedAction } from "./registry";

export type ActionRow = { name: string; label: string; keys: string; args: readonly ActionArg[]; available: boolean; cause: string | undefined };

export type RefusalCode = "unknown-action" | "unknown-argument" | "missing-argument" | "invalid-argument" | "repeated-argument" | "unavailable";

export type ActionResult = { status: "done" } | { status: "awaiting" } | { status: "refused"; code: RefusalCode; message: string };

const refuse = (code: RefusalCode, message: string): ActionResult => ({ status: "refused", code, message });

const schemaOf = (arg: ActionArg) => {
  switch (arg.type) {
    case "string": return v.string();
    case "boolean": return v.pipe(v.picklist(["true", "false"]), v.transform(text => text === "true"));
    case "choice": {
      // SAFETY: a choice declares at least one option.
      const options = arg.options as [string, ...string[]];

      return v.picklist(options);
    }

    case "integer": return v.pipe(v.string(), v.regex(/^-?\d+$/), v.transform(Number), v.minValue(arg.min), v.maxValue(arg.max));
  }
};

const describe = (arg: ActionArg) => `${arg.key}=${arg.type === "integer" ? `${arg.min}–${arg.max}` : arg.type === "choice" ? arg.options.join("|") : arg.type}`;

const causeOf = (row: (typeof ACTION_ROWS)[number]) => modalOpen() ? copy.actionCauseDialog : "inRail" in row && row.inRail ? copy.actionCauseRail : copy.actionCauseFocus;

const bindingsOf = (name: string, focus: Element | null): CapturedAction[] => captureEvery(focus).filter(row => row.name === name);

export const listActions = (focus: Element | null = document.activeElement): ActionRow[] => {
  const open = modalOpen();

  return ACTION_ROWS.map(row => {
    const available = !open && bindingsOf(row.name, focus).some(binding => binding.available());

    return {
      name: row.name, label: row.what,
      keys: "press" in row ? `${CHORDS["leader.open"].keys} ${row.keys}` : row.keys,
      args: row.args ?? [], available, cause: available ? undefined : causeOf(row),
    };
  });
};

export const runAction = (name: string, pairs: readonly (readonly [string, string])[] = [], focus: Element | null = document.activeElement): ActionResult => {
  const row = ACTION_ROWS.find(each => each.name === name);

  if (!row) return refuse("unknown-action", copy.actionUnknown(name));

  const declared = row.args ?? [];
  const given = new Map<string, string>();

  for (const [key, text] of pairs) {
    if (!declared.some(arg => arg.key === key)) return refuse("unknown-argument", copy.actionNoArgument(name, key, declared.map(describe).join(", ")));

    if (given.has(key)) return refuse("repeated-argument", copy.actionRepeated(key));

    given.set(key, text);
  }

  const values: Record<string, ActionValue> = {};

  for (const arg of declared) {
    const text = given.get(arg.key);

    if (text === undefined) {
      if (arg.required) return refuse("missing-argument", copy.actionMissing(name, describe(arg)));
      continue;
    }

    const parsed = v.safeParse(schemaOf(arg), text);

    if (!parsed.success) return refuse("invalid-argument", copy.actionInvalid(arg.key, describe(arg)));

    values[arg.key] = parsed.output;
  }

  const wanted = declared.flatMap(arg => arg.press && arg.key in values ? [arg.press(values[arg.key]!)] : [])[0];
  const target = bindingsOf(name, focus).find(binding => (wanted === undefined || binding.press === wanted) && !modalOpen() && binding.available());

  if (!target) return refuse("unavailable", copy.actionUnavailable(name, causeOf(row)));

  // SAFETY: `values` holds only parsed values of the declared arguments.
  target.run(values as ActionValues);

  return { status: modalOpen() || leaderArmed() ? "awaiting" : "done" };
};

type ActionAnswer = { result: object } | { error: { code: number; message: string } };

const answerList = (focus: Element | null = document.activeElement): ActionAnswer => ({ result: listActions(focus).map(({ cause, ...row }) => cause === undefined ? row : { ...row, cause }) });

const answerRun = async (run: RunParams, focus: Element | null = document.activeElement): Promise<ActionAnswer> => {
  const result = runAction(run.name, run.args.map(pair => [pair.key, pair.value] as const), focus);

  if (result.status === "refused") return { error: { code: result.code === "unavailable" ? -32003 : -32602, message: result.message } };

  if (result.status === "awaiting") return { result };

  // A confirm opens a tick after its key runs, so `awaiting` is read once that has passed.
  await new Promise(resolve => setTimeout(resolve, 0));

  return { result: { status: modalOpen() || leaderArmed() || questionPending() ? "awaiting" : "done" } };
};

export const serveActions = async (calls: Pick<ProjectCalls, "serveActions">): Promise<void> => {
  await calls.serveActions?.(async ({ id, method, params }) => {
    const answer: ActionAnswer = method === "action.list" ? answerList()
      : method === "action.run" && params ? await answerRun(params)
      : { error: { code: -32601, message: copy.actionMethodUnknown(method) } };

    return { jsonrpc: "2.0", id, ...answer };
  });
};
