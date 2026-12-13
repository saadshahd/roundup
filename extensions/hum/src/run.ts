import { z } from "zod";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import shipped from "../defaults/hum.json" with { type: "json" };
import { type CheckRan, tailOf } from "./checks.ts";
import { enter } from "./chart.ts";
import { alwaysStep, declaredKind, eventsOf, interactionOf, KIND_LINE, nextStep, takenKind } from "./machine.ts";
import { type CapEntry, runCapAsk, runCapReached, runsSinceAnswer } from "./run-cap.ts";
import { partsOf } from "./split.ts";
import { panelOf, type Wait } from "./panel.ts";
import { EVENT_MEANINGS } from "./events.ts";
import { brief, rowOf, UNPUSHED } from "./rows.ts";
import { type Change, type Moment, placeChange } from "./decide/risk.ts";
import { HumConfig as Config, type Kind, type Level } from "./schema.ts";
import type { Proof, ReproFiles, Run, Saved } from "./saved.ts";
import picomatch from "picomatch";

/** A Todo as hum reads it: its text and the Pads it links. */
export type TodoText = { readonly id: number; readonly title: string; readonly body: string; readonly refs: readonly string[]; readonly blocked?: boolean; readonly blockers?: readonly number[] };

/** What a step Agent starts with: the Todo it works for places it under hum's Mode (EP13), and the branch gives it a Worktree (HU8). */
export type StepSpawn = {
	readonly prompt: string;
	readonly name: string;
	readonly todo: number;
	readonly worktree: { readonly branch: string };
	/** HU67: the id of the tier's model (`models.list`); never an effort, which is the user's alone. */
	model?: string;
};

/** What hum calls on roundup, so a test stands in a fake host for `$`. */
export type Host = {
	readonly todo: (id: number) => Promise<TodoText>;
	readonly pad: (ref: string) => Promise<string>;
	readonly comments: (id: number) => Promise<readonly { readonly author: string; readonly body: string }[]>;
	readonly settings: () => Promise<{ readonly todosAtOnce: number; readonly runCap: number; readonly runsOn?: string; readonly defaultKind?: string; readonly githubIntake?: boolean }>;
	readonly spawn: (params: StepSpawn) => Promise<{ readonly id: string }>;
	readonly ask: (params: { readonly id: number; readonly text: string; readonly choices: readonly string[] }) => Promise<void>;
	/** HU63: `todo.complete`, where a Todo's kind reached `done` on this Mac. */
	readonly complete: (id: number) => Promise<void>;
	/** HU63: `todo.assign` to the user, where the user stopped the Todo. */
	readonly handToUser: (id: number) => Promise<void>;
	readonly send: (agent: string, body: string) => Promise<void>;
	/** HU75: `todo.comment`, where hum keeps a fix Todo's proof so a restart loses nothing. */
	readonly comment?: (id: number, body: string) => Promise<void>;
	/** HU28: draws the panel of the open questions. */
	readonly show?: (panel: Panel) => Promise<void>;
	readonly hide?: (agent: string) => Promise<void>;
	readonly has: (agent: string) => Promise<boolean>;
	/** HU25: `ci.start` for a step; `refused` when the repo is public (HU13), and the Todo then runs on this Mac. */
	readonly startCi?: (params: CiStart) => Promise<{ readonly refused: boolean }>;
	/** HU25: the Agents on this runner's Rail, where a resumed step's Agent is one of them. */
	readonly agents?: () => Promise<readonly string[]>;
	/** HU78: the id of the Agent on the Rail named `name`, which a run saved without it started. */
	readonly started?: (name: string) => Promise<string | undefined>;
	/** HU64: the Project's check command (`project.get`); none when it has none. */
	readonly checkCommand?: () => Promise<string | undefined>;
	/** HU64: runs the check in the Todo's Worktree on `branch`, or on the base where `onBase`. */
	readonly runCheck?: (params: { readonly command: string; readonly branch: string; readonly onBase: boolean; readonly at?: string | undefined }) => Promise<CheckRan>;
	/** HU67: what the branch's change touches against the base: its paths and size, for `placeChange`. */
	readonly changes?: (branch: string) => Promise<Change>;
	/** HU65: the commit the branch is at and the files it changed against the base, each with its content id. */
	readonly repro?: (branch: string) => Promise<ReproFiles>;
	/** HU65: the content id of each of `paths` on the branch now. */
	readonly blobs?: (branch: string, paths: readonly string[]) => Promise<Readonly<Record<string, string>>>;
	readonly openPr: (change: ReadyChange) => Promise<{ readonly number: number; readonly missingLabels?: readonly string[] }>;
	readonly armAutoMerge: (number: number) => Promise<void>;
	/** HU68: files a split's parts. `create` makes a Todo with its blockers, and `own` makes hum its owner. */
	readonly parts?: {
		readonly create: (part: { readonly title: string; readonly body: string; readonly blockers: readonly number[] }) => Promise<number>;
		readonly own: (id: number) => Promise<void>;
	};
	/** HU86: commits the change a step left in the Worktree on `branch`; a clean Worktree makes no commit. */
	readonly commit?: (branch: string, message: string) => Promise<void>;
	/** HU66: `agent.land` for a step Agent's Worktree, roundup's one Landing; a refusal answers its code and message. */
	readonly land?: (agent: string) => Promise<{ readonly merged: true } | { readonly refused: string }>;
	/** HU66: the branch the Project has checked out, which Landing lands on. */
	readonly base?: () => Promise<string>;
	/** HU66: `github.branchRules`: the base needs a pull request. */
	readonly requiresPr?: (base: string) => Promise<boolean>;
	/** HU66: pushes the base to its remote after a landing; it throws when the push fails or the Project has no remote. */
	readonly pushBase?: (base: string) => Promise<void>;
	/** HU104: the files the step Worktree on `branch` still holds uncommitted, once the Todo is complete. */
	readonly unlanded?: (branch: string) => Promise<readonly string[]>;
	/** HU66: pushes the Worktree's branch to the remote. */
	readonly push?: (branch: string) => Promise<void>;
	/** HU66: `todo.update {pr}`. */
	readonly linkPr?: (id: number, number: number) => Promise<void>;
	/** HU66: the `git patch-id` of the branch's change against the base, which a rebase keeps. */
	readonly patchId?: (branch: string) => Promise<string | undefined>;
	/** HU70: the Todos hum owns that are open, read from roundup. */
	readonly owned?: () => Promise<readonly number[]>;
	readonly landed?: () => Promise<readonly number[]>;
	/** HU70: the run record of a Todo, or none. */
	readonly load?: (id: number) => Promise<Saved | undefined>;
	/** HU70: keeps a Todo's run record, or drops it with `undefined`. */
	readonly save?: (id: number, record: Saved | undefined) => Promise<void>;
};

const PROOF_MARK = "hum-proof: ";

const ProofJson = z.object({ check: z.string(), commit: z.string(), files: z.record(z.string(), z.string()) });

/** What `ci.start` is given (HU13): the step to run on CI and, on an answer, what the user said. */
export type CiStart = { readonly todo: number; readonly step: string; readonly branch: string; readonly answer?: string };

/** A pushed branch and its summary, which a CI step is ready to land (HU27). */
export type ReadyChange = { readonly branch: string; readonly base: string; readonly title: string; readonly body: string; /** HU101: the Todo the change is for, where hum opens the pull request itself. */ readonly todo?: number };

/** What the user answered a question with (HU4): a written text, or the label of a choice. */
export type Answer = { readonly text?: string; readonly choice?: string };

/** The kinds by name, and each role's prompt by the name a step's `invoke.src` gives. */
export type Library = {
	readonly kinds: Readonly<Record<string, Kind>>;
	readonly roles: Readonly<Record<string, string>>;
	/** The skills each role lists in `defaults/hum.json`, by role name. */
	readonly skills?: Readonly<Record<string, readonly string[]>>;
	/** HU67: the config that places a change and picks a model; `defaults/hum.json` where none is given. */
	readonly config?: Config;
};

/** What an Agent's `step-ended` report is answered with: the cause when hum refuses it. */
export type Report = { readonly deny: string } | { readonly done: true };

const branchOf = (todo: number): string => `hum/${todo}`;

/**
 * hum's runs of the Todos it owns. Each call is an event (`owned`, `ended`); hum sets no timer,
 * so a Todo past the Todos-at-once setting waits in `queue` until an event frees a place.
 */
export const createRuns = (host: Host, library: Library) => {
	const runs = new Map<number, Run>();
	const queue: number[] = [];
	const open = new Map<number, Wait>();
	const parked = new Map<number, Run>();
	const kindAsked = new Set<number>();
	const waiting = new Set<number>();
	const chosen = new Map<number, Kind>();
	const onCi = new Map<number, { step: string; branch: string }>();
	const landed = new Set<number>(), through = new Map<number, Run>(), unmoved = new Map<number, Run>();
	let starting = 0;

	const redraw = async (): Promise<void> => {
		if (host.show === undefined) return;

		const ids = new Set([...landed, ...through.keys(), ...runs.keys(), ...parked.keys(), ...unmoved.keys(), ...onCi.keys(), ...kindAsked, ...waiting, ...queue]);
		const rows = await Promise.all([...ids].map((id) => rowOf(id, { landed, runs, parked, unmoved, ended: through, waiting, onCi }, host.todo, nameOf)));
		await host.show(panelOf([...open.values()], rows));
	};

	const nameOf = (kind: Kind): string => Object.entries(library.kinds).find(([, known]) => known === kind)?.[0] ?? "";

	/** HU70: keeps the Todo's run as it is now, or drops the record where hum holds nothing for it. Runs on the runner are its job's, never kept. */
	const persist = async (id: number): Promise<void> => {
		const run = runs.get(id) ?? parked.get(id) ?? through.get(id);
		const wait = open.get(id);
		const ask = wait === undefined ? undefined : { text: wait.text, choices: wait.choices, cap: wait.cap };
		const ci = onCi.get(id);

		if (run?.talks === false) return;

		if (run !== undefined) await host.save?.(id, { run: { ...run, kind: nameOf(run.kind) }, ask, landed: landed.has(id) ? true : undefined });
		else if (ci !== undefined) await host.save?.(id, { ci });
		else if (kindAsked.has(id)) await host.save?.(id, { kindAsked: true, ask });
		else await host.save?.(id, landed.has(id) ? { landed: true } : undefined);

		await redraw();
	};

	const show = async (id: number, run: Run | undefined, text: string, choices: readonly string[], cap?: Wait["cap"]): Promise<void> => {
		const todo = await host.todo(id);
		const steps = run === undefined ? [] : Object.keys(run.kind.machine.states);

		open.set(id, { todo: id, title: todo.title, text, choices, steps, at: Math.max(0, steps.indexOf(run?.state ?? "")), step: run?.state ?? "", cap });
	};

	const ask = async (id: number, run: Run | undefined, text: string, choices: readonly string[], cap?: Wait["cap"]): Promise<void> => {
		await show(id, run, text, choices, cap);
		await persist(id);
		await host.ask({ id, text, choices });
		await redraw();
	};

	const close = async (id: number): Promise<void> => {
		if (open.delete(id)) await redraw();
	};

	const promptOf = async (todo: TodoText, role: string, events: readonly string[], onEvents: boolean): Promise<string> => {
		const pads = await Promise.all(todo.refs.map(async (ref) => `## ${ref}\n${await host.pad(ref)}`));
		const thread = (await host.comments(todo.id)).filter((comment) => !comment.body.startsWith(PROOF_MARK));
		const skills = library.skills?.[role] ?? [];
		const reports = events.map((event) => `- \`rup hum step-ended --event ${event} --agent "$ROUNDUP_AGENT_ID"\`: ${EVENT_MEANINGS.get(event) ?? event}`);

		return [
			library.roles[role] ?? `Step: ${role}`,
			...(skills.length === 0 ? [] : [`## Skills\nReach for ${skills.map((skill) => `\`${skill}\``).join(", ")}.`]),
			...(onEvents ? [`## Report how the step went\nWhen the step ends, run exactly one of these. Add \`--check "<command>"\` to name the command that checks the change.\n${reports.join("\n")}`] : []),
			`# ${todo.title}\n${todo.body}`,
			...pads,
			...(thread.length === 0 ? [] : [`## Comments\n${thread.map((comment) => `- ${comment.author}: ${comment.body}`).join("\n")}`]),
		].join("\n\n");
	};

	/** Follows the `always` transitions of states that run no role and ask nothing, to the first state that does. */
	const settled = (run: Run, from: string, via: string[] = []): string | undefined => {
		let state: string | undefined = from;

		for (let hops = 0; state !== undefined && hops <= Object.keys(run.kind.machine.states).length; hops += 1) {
			const node = run.kind.machine.states[state];

			if (node?.invoke !== undefined || node?.always === undefined || interactionOf(run.kind, state) !== undefined) return state;

			state = alwaysStep(run.kind, state, reads(run));

			if (state !== undefined) via.push(state);
		}

		return state;
	};

	const reads = (run: Run) => ({ touched: () => [], talks: run.talks, review: run.review });
	const config = library.config ?? Config.parse(shipped);

	/** HU67: the model of the most specific `tiers` row for the step's purpose and the change's level; a row naming the role or the level beats one that omits it, and a step before the change has a level takes a row with none. */
	const modelOf = (run: Run, role: string): string | undefined => {
		const purpose = config.roles[role]?.purpose;
		const rows = run.kind.tiers.filter((row) => row.purpose === purpose && row.size === undefined && (row.role === undefined || row.role === role) && (row.level === undefined || row.level === run.level?.name));
		const weight = (row: Kind["tiers"][number]) => (row.role === undefined ? 0 : 2) + (row.level === undefined ? 0 : 1);
		const best = rows.reduce<Kind["tiers"][number] | undefined>((top, row) => (top === undefined || weight(row) > weight(top) ? row : top), undefined);

		return best === undefined ? undefined : config.models[best.tier];
	};

	/** HU67: a docs Todo whose change touches a path outside `docsOnly.paths` takes the fallback kind, on the same branch. */
	const movesKind = (run: Run, change: Change): Kind | undefined => {
		const { kind, paths } = config.docsOnly;

		if (nameOf(run.kind) !== kind || change.paths.every((path) => paths.some((glob) => picomatch(glob, { dot: true })(path)))) return undefined;

		return library.kinds[config.fallbackKind];
	};

	const fixesSinceAnswer = (run: Run): number => {
		const since = run.log.lastIndexOf("answered") + 1;

		return run.fixRuns.filter((at) => at >= since).length;
	};

	/** HU64: a state that invokes `checks` runs the Project's check, never an Agent; a pass is `done`, a failure `error`. */
	const runChecks = async (id: number, run: Run): Promise<void> => {
		const stuck = (why: string, brief: string) => park(id, run, "stuck", `${why} Run again, or stop?`, ["Run again", "Stop"], undefined, brief);
		const command = await host.checkCommand?.();

		if (command === undefined || host.runCheck === undefined) return stuck("check_missing: the Project has no check command; set one with project.setWorktrees.", "the Project has no check command");

		const branch = run.branch ?? branchOf(id);
		let ran = await host.runCheck({ command, branch, onBase: false });

		for (let again = 0; !ran.ok && again < shipped.checkReruns; again += 1) ran = await host.runCheck({ command, branch, onBase: false });

		if (ran.ok) {
			const change = await host.changes?.(branch);

			if (change !== undefined) {
				const moved = movesKind(run, change);

				if (moved !== undefined) {
					run.kind = moved;
					run.level = undefined;
					run.review = undefined;

					return advance(id, run, moved.machine.initial);
				}

				const moment: Moment = { now: Date.now(), base: (await host.base?.()) ?? "", kindFloor: config.kindFloors[nameOf(run.kind)] };
				const placed = placeChange(change, config, new Map(), moment);

				run.level = placed.level;
				run.review = placed.unclear.length > 0 && placed.level.review === "none" ? "agent" : placed.level.review;
			}

			return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
		}

		if (!(await host.runCheck({ command, branch, onBase: true })).ok) return stuck(`The check \`${command}\` also fails on the base.`, "the check fails on the base too");

		run.failure = tailOf(ran.out, shipped.failureTail);

		return advance(id, run, nextStep(run.kind, run.state, "error", reads(run)));
	};

	/** HU66: a landing is done once the base is on the remote; until then the row says so and asks. */
	const pushed = async (id: number, run: Run, state: string, base: string): Promise<void> => {
		try {
			await host.pushBase?.(base);
		} catch {
			run.unpushed = true;

			return park(id, run, "stuck", `The change landed on ${base} here, and ${base} is not on the remote. Push again, or stop?`, ["Push again", "Stop"], undefined, UNPUSHED);
		}

		run.unpushed = undefined;

		return advance(id, run, nextStep(run.kind, state, "merged", reads(run)));
	};

	/** HU66: the change lands through roundup's Landing, or through a pull request where the base requires one. */
	const merge = async (id: number, run: Run, state: string): Promise<void> => {
		run.state = state;
		await persist(id);

		const stuck = (why: string, brief: string) => park(id, run, "stuck", `${why} Run again, or stop?`, ["Run again", "Stop"], undefined, brief);
		const branch = run.branch ?? branchOf(id);

		if (run.approved !== undefined && (await host.patchId?.(branch)) !== run.approved) {
			const review = Object.keys(run.kind.machine.states).find((name) => interactionOf(run.kind, name)?.choices?.some((choice) => choice.event.type === "owner-approved"));

			run.approved = undefined;

			if (review !== undefined) return advance(id, run, review);
		}

		if (run.last === undefined || host.land === undefined || host.base === undefined) return stuck("The step left no Worktree to land.", "landing refused: the step left no Worktree");

		const base = await host.base();

		if (host.requiresPr !== undefined && (await host.requiresPr(base))) {
			if (host.push === undefined || host.linkPr === undefined) return stuck(`${base} needs a pull request, and this Mac cannot open one.`, `landing refused: ${base} needs a pull request`);

			const todo = await host.todo(id);

			await host.push(branch);

			const { number, missingLabels = [] } = await host.openPr({ branch, base, title: todo.title, body: todo.body, todo: id });

			await host.armAutoMerge(number);
			await host.linkPr(id, number);

			return park(id, run, "stuck", `Pull request #${number} is open and merges itself once ${base}'s checks pass; roundup completes the Todo then.${missingLabels.length > 0 ? ` It lacks the label ${missingLabels.join(", ")}, which the repository does not have.` : ""} Run again, or stop?`, ["Run again", "Stop"], undefined, `pull request #${number} is open, waiting for its checks`);
		}

		const landing = await host.land(run.last);

		if ("merged" in landing) return pushed(id, run, state, base);

		const [code = "", ...detail] = landing.refused.split(": ");
		const said = detail.join(": ");

		if (code === "landing_conflict") return stuck(`The change no longer rebases on ${base}; these files conflict: ${said}.`, `landing refused: the change no longer rebases on ${base}`);

		const fixing = Object.entries(run.kind.machine.states).find(([, node]) => node.invoke?.src === "fix")?.[0];

		if (code === "check_failed" && fixing !== undefined) {
			run.failure = tailOf(said, shipped.failureTail);

			return advance(id, run, fixing);
		}

		return stuck(landing.refused, `landing refused: ${brief(said || landing.refused)}`);
	};

	/** HU75: the latest proof the Todo's repro step kept as a comment, which outlives a restart. */
	const recalled = async (id: number): Promise<Proof | undefined> => {
		const kept = (await host.comments(id)).filter((comment) => comment.body.startsWith(PROOF_MARK)).at(-1);

		if (kept === undefined) return undefined;

		try {
			const parsed = ProofJson.safeParse(JSON.parse(kept.body.slice(PROOF_MARK.length)));

			return parsed.success ? parsed.data : undefined;
		} catch {
			return undefined;
		}
	};

	/** HU65: `shows-bug` and `bug-gone` run the repro's own check, never an Agent. */
	const runProof = async (id: number, run: Run, gone: boolean): Promise<void> => {
		const proof = run.proof ?? (await recalled(id));
		const branch = run.branch ?? branchOf(id);

		if (proof === undefined || host.runCheck === undefined) return park(id, run, "stuck", "The repro step reported no check command. Run again, or stop?", ["Run again", "Stop"], undefined, "the repro step reported no check command");

		const reasons: string[] = [];

		for (let again = 0; again < shipped.fixProofRuns; again += 1) {
			const ran = await host.runCheck({ command: proof.check, branch, onBase: false, at: gone ? undefined : proof.commit });

			if (ran.ok === gone) continue;

			if (!gone) {
				enter(run, run.state, ["asking-repro"]);
				run.state = "asking-repro";
				await ask(id, run, `The repro's check \`${proof.check}\` passes without a fix, so it does not show the bug. Write what to try next.`, []);

				return;
			}

			reasons.push(`The check \`${proof.check}\` fails on the change:\n${tailOf(ran.out, shipped.failureTail)}`);

			break;
		}

		if (gone) {
			const paths = Object.keys(proof.files);
			const now = (await host.blobs?.(branch, paths)) ?? proof.files;
			const edited = paths.filter((path) => now[path] !== proof.files[path]);

			if (edited.length > 0) reasons.push(`The change edits the repro's files, which it must leave as the repro wrote them: ${edited.join(", ")}`);
		}

		if (reasons.length > 0) {
			run.failure = reasons.join("\n\n");

			return advance(id, run, nextStep(run.kind, run.state, "error", reads(run)));
		}

		return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
	};

	const continuing = new Map<number, Run>();

	/** HU104: one name for every step of the Todo, so its Rail row names the Todo and no step. HU82: the number leads, and the cut falls on the title. */
	const stepName = (todo: TodoText): string => `#${todo.id} ${todo.title}`.slice(0, 42);

	const startStep = async (id: number, run: Run, answer?: string): Promise<void> => {
		unmoved.delete(id);
		const node = run.kind.machine.states[run.state];

		if (node?.invoke?.src === "checks") return runChecks(id, run);

		if ((node?.invoke?.src === "shows-bug" || node?.invoke?.src === "bug-gone") && host.runCheck !== undefined) return runProof(id, run, node.invoke.src === "bug-gone");

		await persist(id);

		const todo = await host.todo(id);
		const role = node?.invoke?.src ?? run.state;
		const events = role === "repro" ? ["done"] : node?.invoke !== undefined && node.invoke.onDone === undefined ? eventsOf(run.kind, run.state) : [];
		const prompt = await promptOf(todo, role, events, events.length > 0);
		const failure = role === "fix" && run.failure !== undefined ? `\n\n## The failing check's output\n${run.failure}` : "";
		const model = modelOf(run, role);
		const params: StepSpawn = { prompt: `${prompt}${failure}${answer === undefined ? "" : `\n\n## The user's answer\n${answer}`}`, name: stepName(todo), todo: id, worktree: { branch: run.branch ?? branchOf(id) } };

		if (model !== undefined) params.model = model;

		const earlier = run.last;
		const agent = await host.spawn(params);

		Object.assign(run, { agent: agent.id, last: agent.id, agents: { ...run.agents, [run.state]: agent.id } });

		if (earlier !== undefined) await host.hide?.(earlier);

		if (role === "fix") run.fixRuns.push(run.log.length);
		run.log.push("run");
		await persist(id);
	};

	const settle = async (): Promise<void> => {
		const { todosAtOnce } = await host.settings();

		while (queue.length > 0 && runs.size + starting < todosAtOnce) {
			const id = queue[0];

			if (id === undefined) break;

			queue.shift();

			const continued = continuing.get(id);

			if (continued !== undefined) {
				continuing.delete(id);
				runs.set(id, continued);
				starting += 1;

				try {
					await startStep(id, continued);
				} finally {
					starting -= 1;
				}

				continue;
			}

			const todo = await host.todo(id);
			const named = declaredKind(`${todo.title}\n${todo.body}`) ?? takenKind((await host.settings()).defaultKind);
			const kind = chosen.get(id) ?? (named === undefined ? undefined : library.kinds[named]);

			chosen.delete(id);

			if (kind === undefined) {
				kindAsked.add(id);
				await ask(id, undefined, "Which kind of work is this?", Object.keys(library.kinds));

				continue;
			}

			const run: Run = { kind, state: kind.machine.initial, talks: true, log: [], fixRuns: [] };

			if ((await host.settings()).runsOn === "GitHub CI" && host.startCi !== undefined) {
				const started = { todo: id, step: run.state, branch: branchOf(id) };

				if (!(await host.startCi(started)).refused) {
					onCi.set(id, { step: started.step, branch: started.branch });
					await persist(id);

					continue;
				}
			}

			const via: string[] = [];
			const first = settled(run, run.state, via);

			enter(run, "queued", [run.state, ...via]);

			if (first === undefined || run.kind.machine.states[first]?.invoke === undefined) {
				await finish(id);

				continue;
			}

			run.state = first;
			runs.set(id, run);
			starting += 1;

			try {
				await startStep(id, run);
			} finally {
				starting -= 1;
			}
		}
	};

	/** HU68: a part whose blockers are all done starts. */
	const release = async (): Promise<void> => {
		for (const id of [...waiting]) {
			if ((await host.todo(id)).blocked !== true && waiting.delete(id)) queue.push(id);
		}
	};

	const finish = async (id: number): Promise<void> => {
		runs.delete(id);
		await persist(id);
		await settle();
	};

	/** A Todo whose question the user answers next keeps its run but not its place (HU24c), so a waiting Todo starts. */
	const park = async (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: Wait["cap"], why?: string): Promise<void> => {
		run.held = held;
		run.why = why;
		parked.set(id, run);
		await ask(id, run, text, choices, cap);

		return finish(id);
	};

	const stop = async (id: number): Promise<void> => {
		parked.delete(id);
		await persist(id);
		await host.handToUser(id);
		await settle();
	};

	const end = async (id: number, run: Run, state: string | undefined): Promise<void> => {
		const node = state === undefined ? undefined : run.kind.machine.states[state];

		if (node?.tags?.includes("stuck")) {
			return park(id, run, "stuck", `The step ${run.state} ended stuck. Run again, or stop?`, ["Run again", "Stop"], undefined, `${run.state} ended stuck`);
		}

		if (node?.type !== "final") unmoved.set(id, run);

		if (node?.type === "final" && run.talks) {
			const left = (await host.unlanded?.(run.branch ?? branchOf(id))) ?? [];

			run.unlanded = left.length === 0 ? undefined : left;
			landed.add(id);
			through.set(id, run);
			await host.complete(id);

			if (waiting.size > 0) await release();
		}

		return finish(id);
	};

	/** HU68: files the parts the plan's Pad lists as Todos hum owns, each blocked on the parts it waits on. */
	const split = async (id: number, run: Run): Promise<void> => {
		const todo = await host.todo(id);
		const listed = partsOf(await Promise.all(todo.refs.map((ref) => host.pad(ref))));

		if ("refused" in listed || host.parts === undefined) {
			return park(id, run, "stuck", `The plan's parts cannot be filed: ${"refused" in listed ? listed.refused : "this host files no Todos"}. Run again to plan anew, or stop?`, ["Run again", "Stop"], undefined, "the plan's parts cannot be filed");
		}

		const kind = declaredKind(`${todo.title}\n${todo.body}`);
		const made: number[] = [];

		for (const part of listed.parts) {
			const body = kind === undefined || KIND_LINE.test(part.body) ? part.body : `${part.body}\n\nKind: ${kind}`;

			made.push(await host.parts.create({ title: part.title, body, blockers: part.waitsOn.map((place) => made[place - 1] ?? 0) }));
		}

		for (const part of made) await host.parts.own(part);

		return advance(id, run, nextStep(run.kind, run.state, "done", reads(run)));
	};

	const advance = async (id: number, run: Run, to: string | undefined, agent?: string, answer?: string): Promise<void> => {
		const via: string[] = [];
		const next = to === undefined ? undefined : settled(run, to, via);

		if (to === undefined || next === undefined) return end(id, run, undefined);

		enter(run, run.state, [to, ...via]);

		const interaction = interactionOf(run.kind, next);

		if (interaction !== undefined) {
			run.state = next;
			run.waiting = agent;
			await ask(id, run, interaction.label, interaction.choices?.map((c) => c.label) ?? []);

			return;
		}

		if (run.kind.machine.states[next]?.invoke === undefined) {
			if (run.talks && run.kind.machine.states[next]?.on?.merged !== undefined && host.land !== undefined) return merge(id, run, next);

			return end(id, run, next);
		}

		run.state = next;

		if (run.kind.machine.states[next]?.invoke?.src === "split") return split(id, run);

		if (run.kind.machine.states[next]?.invoke?.src === "fix" && fixesSinceAnswer(run) >= shipped.maxFixRuns) {
			return park(id, run, "stuck", `The change still fails after ${shipped.maxFixRuns} fix runs since your last answer. Run again, or stop?`, ["Run again", "Stop"], undefined, `check failed after ${shipped.maxFixRuns} tries`);
		}

		const { runCap } = await host.settings();

		if (runCapReached(run.log, runCap)) {
			const { question, choices } = runCapAsk(runCap);

			return park(id, run, "cap", question, choices, { runs: runsSinceAnswer(run.log) });
		}

		await startStep(id, run, answer);
	};

	const tracked = (id: number): boolean => runs.has(id) || parked.has(id) || onCi.has(id) || kindAsked.has(id) || waiting.has(id) || queue.includes(id) || unmoved.has(id);

	/** hum became the Todo's owner (HU4): it starts the kind's first step, or waits its turn. A Todo `restore` took back is no new one, and a record left from an earlier hold is dropped. */
	const own = async (id: number): Promise<void> => {
		if (tracked(id)) return;

		await host.save?.(id, undefined);

		if ((await host.todo(id)).blocked === true) {
			waiting.add(id);
			await redraw();

			return;
		}

		queue.push(id);
		await settle();
		await redraw();
	};

	/** HU70: takes a Todo back at its saved state, or says it holds none. A step Agent that ended while hum was down is told by the `ended` frame roundup held. */
	const take = async (id: number, saved: Saved | undefined): Promise<boolean> => {
		if (saved?.ci !== undefined) {
			onCi.set(id, saved.ci);

			return true;
		}

		if (saved?.kindAsked === true && saved.ask !== undefined) {
			kindAsked.add(id);
			await show(id, undefined, saved.ask.text, saved.ask.choices);

			return true;
		}

		const kind = saved?.run === undefined ? undefined : library.kinds[saved.run.kind];

		if (saved?.run === undefined || kind === undefined) return false;

		const run: Run = { ...saved.run, kind, log: saved.run.log.slice(), fixRuns: saved.run.fixRuns.slice() };

		if (saved.ask !== undefined) await show(id, run, saved.ask.text, saved.ask.choices, saved.ask.cap);

		if (run.held === undefined) runs.set(id, run);
		else parked.set(id, run);

		const adopted = saved.ask === undefined && run.agent === undefined ? await host.started?.(stepName(await host.todo(id))) : undefined;

		if (adopted !== undefined && adopted !== run.last) {
			run.agent = adopted;
			run.last = adopted;
			run.agents = { ...run.agents, [run.state]: adopted };
			run.log.push("run");
			await persist(id);
		} else if (saved.ask === undefined && run.agent === undefined) {
			starting += 1;

			try {
				await startStep(id, run);
			} finally {
				starting -= 1;
			}
		}

		return true;
	};

	/** HU115: a build step's change is committed on its branch before the check starts. A failed commit holds the Todo at its step with a question; false then. */
	const commitBuild = async (id: number, run: Run, anyStep = false): Promise<boolean> => {
		if (!anyStep && !["build", "fix"].includes(run.kind.machine.states[run.state]?.invoke?.src ?? run.state)) return true;

		try {
			await host.commit?.(run.branch ?? branchOf(id), `#${id} ${(await host.todo(id)).title}`);

			return true;
		} catch (error) {
			run.agent = undefined;

			return ask(id, run, `hum could not commit the change the step left, so the check has not run: ${error instanceof Error ? error.message : String(error)} Say when it is fixed.`, []).then(() => false);
		}
	};

	/** A step's Agent ended with `result` (HU115: a build step's change is committed first): hum gives it to the kind's machine and starts the next step. */
	const ended = async (agent: string, result: "done" | "error", committed = false): Promise<void> => {
		const found = [...runs].find(([, run]) => run.agent === agent);

		if (found === undefined) return;

		const [id, run] = found;

		if (!committed && !(await commitBuild(id, run))) return;

		const next = nextStep(run.kind, run.state, result, reads(run));
		const waiting = run.agent;
		const events = eventsOf(run.kind, run.state);

		run.agent = undefined;

		if (result === "done" && next === undefined && events.length > 0) {
			run.unreported = events;
			await ask(id, run, "Which way did the step go?", events);

			return;
		}

		return advance(id, run, next, waiting);
	};

	return {
		/** HU70: at `register`, hum takes back each open Todo it owns: the runs it saved first, so a run's place counts before a Todo with none starts. */
		restore: async (): Promise<void> => {
			const ids = (await host.owned?.()) ?? [];
			const fresh: number[] = [];

			for (const id of (await host.landed?.()) ?? []) {
				const saved = await host.load?.(id);
				const kind = saved?.run === undefined ? undefined : library.kinds[saved.run.kind];

				landed.add(id);

				if (saved?.run !== undefined && kind !== undefined) through.set(id, { ...saved.run, kind, log: saved.run.log.slice(), fixRuns: saved.run.fixRuns.slice() });
			}

			for (const id of ids) if (!tracked(id) && !(await take(id, await host.load?.(id)))) fresh.push(id);

			for (const id of fresh) await own(id);

			await redraw();
		},

		/** HU25, on the runner: runs the step the payload names, and `ended` then runs the steps after it in this job until one needs the user or the change is ready to land. */
		step: async ({ todo: id, step, branch, answer }: CiStart): Promise<void> => {
			const todo = await host.todo(id);
			const named = declaredKind(`${todo.title}\n${todo.body}`) ?? takenKind((await host.settings()).defaultKind);
			const kind = named === undefined ? undefined : library.kinds[named];

			if (kind === undefined) return ask(id, undefined, "Which kind of work is this?", Object.keys(library.kinds));

			const run: Run = { kind, state: step, branch, talks: false, log: [], fixRuns: [] };

			run.state = settled(run, step) ?? step;
			const [resumed] = answer === undefined ? [] : ((await host.agents?.()) ?? []);

			runs.set(id, run);

			if (resumed === undefined) return startStep(id, run, answer);

			run.agent = resumed;
			run.log.push("answered");
			await host.send(resumed, answer ?? "");
		},

		/** A CI step pushed its branch and could not open the pull request (HU27): roundup opens it through the user's `gh`, and arms auto-merge once it is open. */
		ready: async (change: ReadyChange): Promise<void> => {
			const { number } = await host.openPr(change);

			await host.armAutoMerge(number);
		},

		owned: own,

		/** HU68, HU74: the last open blocker of a Todo hum owns is done, so a part that waited starts, one that waited before a restart too, since the frame goes only to its owner. */
		unblocked: async (id: number): Promise<void> => {
			if (!waiting.delete(id)) {
				if (runs.has(id) || queue.includes(id)) return;

				if ((await host.todo(id)).blocked === true) {
					waiting.add(id);

					return;
				}
			}

			queue.push(id);
			await settle();
			await redraw();
		},

		ended,

		/** HU86: a step's Agent finished its turn: hum commits the change it left, then moves the Todo on as for `done`. */
		idle: async (agent: string): Promise<void> => {
			const found = [...runs].find(([, run]) => run.agent === agent);

			if (found === undefined || !(await commitBuild(found[0], found[1], true))) return;

			return ended(agent, "done", true);
		},

		/** A step's Agent reported `event` (HU62): hum moves the Todo's machine on it and starts what comes next. Only the Todo's current step Agent is heard. */
		reported: async ({ agent, event, check }: { agent: string; event: string; check?: string }): Promise<Report> => {
			const found = [...runs].find(([, run]) => run.agent === agent);

			if (found === undefined) return { deny: "no Todo's current step is run by this Agent, so the report changes nothing" };

			const [id, run] = found;
			const takes = run.kind.machine.states[run.state]?.invoke?.src === "repro" ? ["done"] : eventsOf(run.kind, run.state);

			if (!takes.includes(event)) return { deny: `the step ${run.state} takes ${takes.length === 0 ? "no events" : `only ${takes.join(", ")}`}, not ${event}` };

			if (!(await commitBuild(id, run))) return { done: true };

			if (check !== undefined) run.check = check;

			if (check !== undefined && run.kind.machine.states[run.state]?.invoke?.src === "repro") {
				const repro = await host.repro?.(run.branch ?? branchOf(id));

				if (repro !== undefined) {
					run.proof = { check, ...repro };
					await host.comment?.(id, PROOF_MARK + JSON.stringify(run.proof));
				}
			}

			run.agent = undefined;
			await advance(id, run, nextStep(run.kind, run.state, event, reads(run)), agent);

			return { done: true };
		},

		/** The check command the latest report of the Todo's run gave (HU65). */
		check: (id: number): string | undefined => runs.get(id)?.check,

		/** What the Todo's repro step reported: its check, commit and files (HU65). */
		proof: (id: number): Proof | undefined => runs.get(id)?.proof,

		/** The user answered the question hum asked on the Todo (HU5): a still living waiting Agent gets it as a Message, a new step gets it in its prompt where roundup ended the Agent, and the machine takes its answer event. */
		answered: async (id: number, answer: Answer): Promise<void> => {
			const ci = onCi.get(id);

			if (ci !== undefined && host.startCi !== undefined) {
				await close(id);
				await host.startCi({ todo: id, ...ci, answer: answer.choice ?? answer.text ?? "" });

				return;
			}

			const run = runs.get(id) ?? parked.get(id);
			const interaction = run && interactionOf(run.kind, run.state);

			await close(id);

			if (run === undefined) {
				if (!kindAsked.has(id)) return;

				const said = answer.choice ?? answer.text ?? "";
				const kind = library.kinds[said] ?? Object.entries(library.kinds).find(([name]) => said.split(/\W+/).includes(name))?.[1];

				if (kind === undefined) return ask(id, undefined, "Which kind of work is this?", Object.keys(library.kinds));

				kindAsked.delete(id);
				chosen.set(id, kind);
				queue.push(id);

				return settle();
			}

			if (run.held !== undefined) {
				const held = run.held;
				const picked = answer.choice ?? answer.text ?? "";
				const again = run.unpushed === true ? "Push again" : held === "stuck" ? "Run again" : "Continue";

				if (picked === "Stop") return stop(id);

				if (picked !== again) return ask(id, run, run.unpushed === true ? "Push again, or stop?" : held === "stuck" ? "Run again, or stop?" : runCapAsk((await host.settings()).runCap).question, run.unpushed === true ? ["Push again", "Stop"] : held === "stuck" ? ["Run again", "Stop"] : [...runCapAsk(0).choices]);

				run.held = undefined;

				parked.delete(id);

				if (run.unpushed === true && host.base !== undefined) return pushed(id, run, run.state, await host.base());

				if (held === "stuck") {
					chosen.set(id, run.kind);
					queue.unshift(id);

					return settle();
				}

				run.log.push("answered");

				if (runs.size + starting >= (await host.settings()).todosAtOnce) {
					continuing.set(id, run);
					queue.unshift(id);

					return;
				}

				runs.set(id, run);

				return startStep(id, run);
			}

			if (run.unreported !== undefined) {
				const picked = run.unreported.find((event) => event === (answer.choice ?? answer.text));
				const to = picked === undefined ? undefined : nextStep(run.kind, run.state, picked, reads(run));

				if (to === undefined) return;

				run.unreported = undefined;
				run.log.push("answered");

				return advance(id, run, to);
			}

			if (interaction === undefined) return;

			const event = interaction.choices?.find((c) => c.label === (answer.choice ?? answer.text))?.event.type ?? (answer.choice === undefined ? interaction.textEvent : undefined);
			const next = event === undefined ? undefined : nextStep(run.kind, run.state, event, reads(run));

			if (next === undefined) return;

			if (event === "owner-approved") run.approved = await host.patchId?.(run.branch ?? branchOf(id));

			const said = answer.choice ?? answer.text ?? "";
			const living = run.waiting !== undefined && (await host.has(run.waiting));

			if (living && run.waiting !== undefined) await host.send(run.waiting, said);

			run.waiting = undefined;
			run.log.push("answered");

			return advance(id, run, next, undefined, living ? undefined : said);
		},

		/** The user or an Agent took the Todo back, or its lease lapsed (HU4): roundup stopped the Agents, and hum drops the Todo's run and starts nothing more for it. */
		dropped: async (id: number): Promise<void> => {
			const at = queue.indexOf(id);

			if (at >= 0) queue.splice(at, 1);

			onCi.delete(id);
			waiting.delete(id);
			kindAsked.delete(id);
			chosen.delete(id);
			parked.delete(id);
			through.delete(id);
			unmoved.delete(id);

			await close(id);

			if (runs.has(id)) await finish(id);
			else await persist(id);
		},
	};
};
