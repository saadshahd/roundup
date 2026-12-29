import type { Row, Turn, Wait } from "./panel.ts";
import type { Held } from "./chart.ts";
import type { Kind } from "./schema.ts";
import { interactionOf, typedEnd } from "./machine.ts";
import { factsOf, hasStep, merges, pathOf, stepOf } from "./path.ts";
import type { Tally } from "./saved.ts";
import { usualStep, usualTotal } from "./usual.ts";
import type { SkipAsk } from "./skip.ts";
import { waitsOn } from "./parts.ts";
import { fixesSinceAnswer, NAME_OF_SOURCE } from "./steps.ts";

export const brief = (text: string): string => {
	const words = (text.split(/(?<=[.!?])\s/)[0] ?? text).replace(/\.$/, "").split(/\s+/);

	return words.length > 12 ? `${words.slice(0, 12).join(" ")}…` : words.join(" ");
};

export const UNPUSHED = "landed locally, not pushed";

type Places = {
	readonly stopped: ReadonlySet<number>;
	readonly stoppedPr?: ReadonlySet<number> | undefined;
	readonly base?: (() => Promise<string>) | undefined;
	readonly fixCap: number;
	readonly landed: ReadonlySet<number>;
	readonly deleting?: ReadonlySet<number> | undefined;
	readonly stoppedAt?: ReadonlyMap<number, number> | undefined;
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
	readonly tally?: Tally | undefined;
	readonly late?: ReadonlyMap<number, string> | undefined;
	readonly nameOf?: ((kind: Kind) => string) | undefined;
	readonly needsPr?: (() => Promise<boolean>) | undefined;
	readonly link?: ((number: number) => Promise<string | undefined>) | undefined;
	readonly skipping?: ReadonlyMap<number, SkipAsk> | undefined;
	readonly types?: readonly string[] | undefined;
	readonly kindAsked?: ReadonlySet<number> | undefined;
};

const LINE = ["next", "2nd in line", "3rd in line"];

const lineChip = (at: number): string => LINE[at] ?? `${at + 1}th in line`;

const PHASE = new Map([["Talk", 0], ["Plan", 1], ["Build", 2], ["Checks", 3], ["Review", 4], ["Merge", 5]]);

const rungOf = (kind: Kind, state: string): number => PHASE.get(stepOf(kind, state) ?? "") ?? 2;

const turnOf = (kind: Kind, state: string, idle: boolean): Turn => {
	const node = kind.machine.states[state];

	if (node?.tags?.includes("talk") === true) return idle ? "you" : "agent";

	const src = node?.invoke?.src;

	return src === "checks" || src === "bug-gone" || node?.on?.merged !== undefined ? "hum" : "agent";
};


export type Standing = {
	readonly kind: Kind | undefined;
	readonly name: string;
	readonly done: boolean;
	readonly unreviewed: boolean;
	readonly finished: boolean;
	readonly dropped: boolean;
	readonly pr: boolean;
	readonly stuck: boolean;
	readonly silent: boolean;
	readonly asking: boolean;
	readonly blocker: string | undefined;
	readonly parts?: number | undefined;
	readonly base: string | undefined;
	readonly review: boolean | undefined;
	readonly needsPr: boolean;
	readonly reviewSkip?: "check" | "approval" | "plain" | undefined;
	readonly ghApproved?: boolean | undefined;
	readonly tally: Tally[string] | undefined;
	readonly usually?: string | undefined;
};

export const NONE: Standing = { kind: undefined, name: "", done: false, unreviewed: false, finished: false, dropped: false, pr: false, stuck: false, silent: false, asking: false, blocker: undefined, base: undefined, review: undefined, needsPr: false, tally: undefined };

export type Odds = { verdict: string; tone: "text" | "amber" | "red" | "accent" | "green"; ticks?: string; ratio?: string; note?: string };

const ticksOf = (landed: number, ended: number): string => {
	const lit = Math.round((landed / ended) * 10);

	return "▮".repeat(lit) + "▯".repeat(10 - lit);
};

export const oddsOf = (at: Standing): Odds | undefined => {
	if (at.done) return undefined;

	if (at.dropped) return at.pr ? { verdict: "PR open", tone: "accent" } : undefined;

	if (at.stuck) return { verdict: "Blocked", tone: "red", note: "no Agent is on it" };

	if (at.silent) return { verdict: "Blocked", tone: "red", note: "its Agent is silent" };

	if (at.parts !== undefined && at.parts > 0) return { verdict: "Waiting", tone: "text", note: "after its parts" };

	if (at.blocker !== undefined) return { verdict: "Waiting", tone: "text", note: `after ${at.blocker}` };

	if (at.kind === undefined) return { verdict: "No history", tone: "text", note: "type not known yet" };

	if (!merges(at.kind)) return undefined;

	if ((at.reviewSkip === "approval" || at.reviewSkip === "plain") && at.ghApproved !== true) return { verdict: "Blocked", tone: "red", note: "it will merge without a review" };

	if (at.review === false && at.reviewSkip === undefined) return at.needsPr ? { verdict: "Uncertain", tone: "amber", note: "after review on GitHub" } : { verdict: "Blocked", tone: "red", note: "it will merge without a review" };

	if (at.tally === undefined || at.tally.ended === 0) return { verdict: "No history", tone: "text", note: `no ended ${at.name} Todo yet` };

	const { ended, landed } = at.tally;
	const likely = landed * 4 >= ended * 3 && ended >= 2;
	const timing = at.usually === undefined ? undefined : `usually ${at.usually}`;
	const note = [at.asking ? "once you answer" : undefined, ended < 10 && likely ? "little evidence" : undefined, timing].filter((part) => part !== undefined).join(", ");

	const made: Odds = { verdict: likely ? "Likely" : "Uncertain", tone: likely ? "green" : "amber", ticks: ticksOf(landed, ended), ratio: `${landed}/${ended} ${at.name}` };

	if (note !== "") made.note = note;

	return made;
};

const PARTS_AT_WORK = "Its parts are at work.";

const pickOf = (options: readonly string[], at: { readonly kindName: string | undefined; readonly run: Held | undefined; readonly asked: Wait | undefined; readonly kindAsked: boolean; readonly partsAtWork: boolean }): Row["pick"] => {
	if (at.kindAsked && at.run === undefined) return { options, value: undefined, why: at.asked?.text ?? "", off: false };

	return at.run?.pick === undefined || at.kindName === undefined || at.kindName === "" ? undefined : { options, value: at.kindName, why: at.partsAtWork ? PARTS_AT_WORK : at.run.pick.why, off: at.partsAtWork };
};

const droppedLine = async (id: number, at: Places, todo: (id: number) => Promise<{ blockers?: readonly number[] | undefined }>): Promise<string> => {
	if (at.stoppedPr?.has(id) === true) return "Review · PR open";

	const by = ((await todo(id)).blockers ?? []).find((blocker) => !at.landed.has(blocker));

	return by === undefined ? "branch kept" : `after #${by}`;
};

const rowOf = async (id: number, at: Places, todo: (id: number) => Promise<{ title: string; blockers?: readonly number[] | undefined }>): Promise<Row> => {
	if (at.stopped.has(id)) return { todo: id, title: (await todo(id)).title, place: "stopped", turn: undefined, rung: -1, skipped: false, chip: "stopped", after: await droppedLine(id, at, todo), line: undefined, cause: undefined, agents: {}, step: undefined, wait: undefined, review: false, unlanded: [], fixing: undefined, pr: undefined, unreviewed: false, note: undefined, now: undefined, facts: [], path: [], odds: oddsOf({ ...NONE, dropped: true, pr: at.stoppedPr?.has(id) === true }), deleting: at.deleting?.has(id) === true, endedAt: at.stoppedAt?.get(id) };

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
		names[reached] = NAME_OF_SOURCE.get(states[name]?.invoke?.src ?? "") ?? stepOf(kind, name) ?? "";
	}

	const parkedAt = done || queued || at.waiting.has(id) && !stuck;
	const turn: Turn | undefined = parkedAt ? undefined : stuck ? "stuck" : asked !== undefined ? "you" : kind === undefined || state === undefined ? "agent" : turnOf(kind, state, at.idle.has(id));
	const current = state === undefined ? undefined : NAME_OF_SOURCE.get(states[state]?.invoke?.src ?? "");

	const kindName = kind === undefined ? undefined : (at.nameOf?.(kind) ?? "");
	const finished = done && !at.unreviewed.has(id) && run !== undefined && kind !== undefined && !Object.keys(states).some((name) => run.taken?.some(([, to]) => to === name) === true && states[name]?.on?.merged !== undefined);
	const silent = asked !== undefined && asked.text.includes(" is silent: ");
	const gone = asked !== undefined && asked.text.includes("stopped without reporting");
	const blocker = !done && (queued || at.waiting.has(id)) && by !== undefined && !at.landed.has(by) ? (await todo(by)).title : undefined;
	const owner = [...at.parked, ...at.runs].find(([, held]) => held.parts?.some((part) => part.id === id) === true);
	const parentOf = owner === undefined ? undefined : { at: (owner[1].parts?.findIndex((part) => part.id === id) ?? 0) + 1, of: owner[1].parts?.length ?? 0, parent: owner[0] };
	const entry = kindName === undefined ? undefined : at.tally?.[kindName];
	const route = run === undefined || kind === undefined ? undefined : pathOf({ todo: id, kind, held: run, state, done, turn, question: asked?.text, link: run.pr === undefined ? undefined : await at.link?.(run.pr.number), partOf: parentOf, skipAsk: at.skipping?.get(id), usual: usualTotal(entry) });
	const step = route?.find((each) => each.mark === "now" || each.mark === "now-yours" || each.mark === "failed")?.name;
	const review = run === undefined || kind === undefined ? undefined : hasStep(kind, run, done ? undefined : state, "Review");
	const lateStep = parkedAt || asked !== undefined || turn === "you" || turn === "stuck" ? undefined : at.late?.get(id);
	const odds = oddsOf({ kind, name: kindName ?? "", done, unreviewed: at.unreviewed.has(id), finished, dropped: false, pr: false, stuck: stuck || gone, silent, asking: asked !== undefined, blocker, parts: !done && run?.parts !== undefined ? waitsOn(run.parts, at.landed) : undefined, base: at.unreviewed.has(id) ? await at.base?.() : undefined, review, needsPr: review === false && !done && kind !== undefined && merges(kind) && (await at.needsPr?.()) === true, tally: entry, usually: lateStep === undefined ? undefined : usualStep(entry, lateStep), reviewSkip: run?.reviewSkip, ghApproved: run?.ghApproved });
	const sentence = done ? (at.unreviewed.has(id) ? "It merged without a review." : finished ? "It finished." : "It landed.") : stuck ? (held?.why ?? "It cannot go on.") : asked !== undefined ? asked.text : queued ? "It waits in hum's line." : at.waiting.has(id) ? (run?.parts === undefined ? `Waits for ${blocker ?? "another Todo"}. Hum starts it then.` : `Waits on ${waitsOn(run.parts, at.landed)} of ${run.parts.length} parts`) : run?.issue?.waiting === true ? `GitHub is building Issue #${run.issue.number}.` : turn === "hum" ? `hum is running the ${(step ?? "step").toLowerCase()}.` : `${step ?? "An"} Agent is working on it.`;

	const pick = at.types === undefined ? undefined : pickOf(at.types, { kindName, run, asked, kindAsked: at.kindAsked?.has(id) === true, partsAtWork: !done && run?.parts?.some((part) => part.answer === undefined && !at.landed.has(part.id) && !at.unreviewed.has(part.id)) === true });

	const endedStuck = stuck && run?.agent === undefined && run?.issue?.waiting !== true;

	return {
		todo: id,
		kindName,
		pick: (done || endedStuck) && pick !== undefined ? { ...pick, off: true } : pick,
		made: run?.changed?.made,
		partOf: parentOf?.parent,
		now: sentence,
		path: route ?? [],
		facts: factsOf({ todo: id, turn, step, since: run?.since, ended: done, late: lateStep !== undefined }),
		odds,
		deleting: at.deleting?.has(id) === true,
		late: lateStep !== undefined,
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
		skipAsk: at.skipping?.get(id),
		unlanded: at.landed.has(id) ? (at.ended.get(id)?.unlanded ?? []) : [],
		since: run?.since,
		endedAt: done ? run?.endedAt : undefined,
		finished,
		pr: done ? undefined : run?.pr?.number,
		unreviewed: at.unreviewed.has(id),
		note: done ? run?.note : undefined,
		fixing: at.runs.has(id) && !parkedAt && state !== undefined && states[state]?.invoke?.src === "fix" ? `${fixesSinceAnswer(at.runs.get(id) ?? {})}/${at.fixCap}` : undefined,
	};
};

export const rowsOf = (ids: Iterable<number>, at: Places, host: { readonly todo: Parameters<typeof rowOf>[2]; readonly changes?: (branch: string) => Promise<{ readonly paths: readonly string[]; readonly files?: readonly { readonly path: string; readonly added: number; readonly removed: number }[] | undefined }> }, branchOf: (todo: number) => string): Promise<Row[]> =>
	Promise.all([...new Set([...ids, ...at.waiting])].map(async (id) => {
		const row = await rowOf(id, at, host.todo);

		const branch = row.place === "queued" || row.place === "waiting" ? undefined : branchOf(id);

		return row.review ? { ...row, branch, files: (await host.changes?.(branchOf(id)))?.files } : { ...row, branch };
	}));
