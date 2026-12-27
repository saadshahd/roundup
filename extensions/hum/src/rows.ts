import { LADDER, type Row, type Turn, type Wait } from "./panel.ts";
import type { Held } from "./chart.ts";
import type { Kind } from "./schema.ts";
import { interactionOf } from "./machine.ts";
import { fixesSinceAnswer } from "./steps.ts";

export const brief = (text: string): string => {
	const words = (text.split(/(?<=[.!?])\s/)[0] ?? text).replace(/\.$/, "").split(/\s+/);

	return words.length > 12 ? `${words.slice(0, 12).join(" ")}…` : words.join(" ");
};

export const UNPUSHED = "landed locally, not pushed";

type Places = {
	readonly stopped: ReadonlySet<number>;
	readonly fixCap: number;
	readonly landed: ReadonlySet<number>;
	readonly unreviewed: ReadonlySet<number>;
	readonly runs: ReadonlyMap<number, Held>;
	readonly parked: ReadonlyMap<number, Held>;
	readonly unmoved: ReadonlyMap<number, Held>;
	readonly waiting: ReadonlySet<number>;
	readonly ended: ReadonlyMap<number, Held>;
	readonly onCi: ReadonlyMap<number, { readonly step: string }>;
	readonly queue: readonly number[];
	readonly open: ReadonlyMap<number, Wait>;
	readonly idle: ReadonlySet<number>;
};

const LINE = ["next", "2nd in line", "3rd in line"];

const lineChip = (at: number): string => LINE[at] ?? `${at + 1}th in line`;

const RUNG_OF_SOURCE = new Map<string, number>([["ideate", 0], ["shape", 0], ["plan", 1], ["plan-after-talk", 1], ["split", 1], ["checks", 3], ["bug-gone", 3], ["fix", 3], ["review", 4]]);

const NAME_OF_SOURCE = new Map<string, string>([["ideate", "Talk"], ["shape", "Talk"], ["plan", "Plan"], ["plan-after-talk", "Plan"], ["split", "Plan"], ["build", "Build"], ["repro", "Build"], ["confirm", "Build"], ["fix", "Fix"], ["review", "Review"]]);

const rungOf = (kind: Kind, state: string): number => {
	const node = kind.machine.states[state];

	if (node?.tags?.includes("talk") === true) return 0;

	if (node?.invoke !== undefined) return RUNG_OF_SOURCE.get(node.invoke.src) ?? 2;

	if (interactionOf(kind, state)?.choices?.some((choice) => choice.event.type === "owner-approved") === true) return 4;

	return node?.on?.merged !== undefined ? 5 : 2;
};

const turnOf = (kind: Kind, state: string, idle: boolean): Turn => {
	const node = kind.machine.states[state];

	if (node?.tags?.includes("talk") === true) return idle ? "you" : "agent";

	const src = node?.invoke?.src;

	return src === "checks" || src === "bug-gone" || node?.on?.merged !== undefined ? "hum" : "agent";
};

const rowOf = async (id: number, at: Places, todo: (id: number) => Promise<{ title: string; blockers?: readonly number[] | undefined }>): Promise<Row> => {
	if (at.stopped.has(id)) return { todo: id, title: (await todo(id)).title, place: "stopped", turn: undefined, rung: -1, skipped: false, chip: "stopped", after: undefined, line: undefined, cause: undefined, agents: {}, step: undefined, wait: undefined, review: false, unlanded: [], fixing: undefined, pr: undefined, unreviewed: false, note: undefined };

	const held = at.parked.get(id) ?? at.unmoved.get(id);
	const run = at.runs.get(id) ?? held ?? at.ended.get(id);
	const { title, blockers = [] } = await todo(id);
	const stuck = held !== undefined && (at.unmoved.has(id) || held.held === "stuck");
	const asked = at.open.get(id);
	const queued = !at.landed.has(id) && !at.unreviewed.has(id) && !stuck && asked === undefined && (at.queue.includes(id) || run === undefined && !at.onCi.has(id) && !at.waiting.has(id));
	const by = blockers.find((blocker) => !at.landed.has(blocker)) ?? blockers[0];
	const kind = run?.kind;
	const states = kind?.machine.states ?? {};
	const arrived = run?.taken?.findLast(([, to]) => to === "stuck")?.[0];
	const where = stuck ? (arrived ?? (run?.entered !== undefined && run.entered !== "stuck" ? run.entered : undefined) ?? run?.state) : run?.state;
	const state = where !== undefined && states[where] !== undefined ? where : undefined;
	const done = at.landed.has(id) || at.unreviewed.has(id);
	const rung = done ? 6 : state === undefined || kind === undefined ? -1 : rungOf(kind, state);
	const holders = [...at.runs.keys()].map((holder) => `#${holder}`);
	const agents: Record<number, string> = {};
	const names: Record<number, string> = {};

	for (const [name, agent] of Object.entries(run?.agents ?? {})) {
		if (kind === undefined || states[name] === undefined) continue;

		const reached = rungOf(kind, name);

		agents[reached] = agent;
		names[reached] = NAME_OF_SOURCE.get(states[name]?.invoke?.src ?? "") ?? LADDER[reached] ?? "";
	}

	const parkedAt = done || queued || at.waiting.has(id) && !stuck;
	const turn: Turn | undefined = parkedAt ? undefined : stuck ? "stuck" : asked !== undefined ? "you" : kind === undefined || state === undefined ? "agent" : turnOf(kind, state, at.idle.has(id));
	const current = state === undefined ? undefined : NAME_OF_SOURCE.get(states[state]?.invoke?.src ?? "");

	return {
		todo: id,
		title,
		place: done ? "landed" : parkedAt ? (queued ? "queued" : "waiting") : "running",
		turn,
		rung: parkedAt || done ? rung : Math.max(0, rung),
		skipped: run?.clear === true,
		chip: queued && at.queue.includes(id) ? lineChip(at.queue.indexOf(id)) : queued ? "queued" : at.waiting.has(id) ? (by === undefined ? "waits" : `waits on #${by}`) : undefined,
		after: queued && at.queue.includes(id) && holders.length > 0 ? `Starts after ${holders.join(" or ")}` : undefined,
		line: at.queue.includes(id) ? at.queue.indexOf(id) : undefined,
		cause: stuck ? (held?.why ?? `${run?.state ?? ""} ended, no step started`) : undefined,
		agents,
		step: current ?? names[rung],
		wait: asked,
		review: kind !== undefined && state !== undefined && rung === 4 && interactionOf(kind, state) !== undefined && at.open.has(id),
		unlanded: at.landed.has(id) ? (at.ended.get(id)?.unlanded ?? []) : [],
		pr: done ? undefined : run?.pr?.number,
		unreviewed: at.unreviewed.has(id),
		note: done ? run?.note : undefined,
		fixing: at.runs.has(id) && !parkedAt && state !== undefined && states[state]?.invoke?.src === "fix" ? `${fixesSinceAnswer(at.runs.get(id) ?? {})}/${at.fixCap}` : undefined,
	};
};

export const rowsOf = (ids: Iterable<number>, at: Places, host: { readonly todo: Parameters<typeof rowOf>[2]; readonly changes?: (branch: string) => Promise<{ readonly paths: readonly string[]; readonly files?: readonly { readonly path: string; readonly added: number; readonly removed: number }[] | undefined }> }, branchOf: (todo: number) => string): Promise<Row[]> =>
	Promise.all([...ids].map(async (id) => {
		const row = await rowOf(id, at, host.todo);

		return row.review ? { ...row, files: (await host.changes?.(branchOf(id)))?.files } : row;
	}));
