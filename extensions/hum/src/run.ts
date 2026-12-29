import type { CiStart, Host, ReadyChange, StepSpawn, TodoText } from "./host.ts";
import shipped from "../defaults/hum.json" with { type: "json" };
import { enter } from "./chart.ts";
import { declaredKind, eventsOf, interactionOf, isClear, nextStep, takenKind, talksAt } from "./machine.ts";
import { runCapAsk, runCapReached, runsSinceAnswer } from "./run-cap.ts";
import { noteReply, refusal, handing, accepted, adoptable, agentName, choiceOf, groupOf, wholeOf, startedOn, finishing, FINISHED, fixesSinceAnswer, kindAndVersion, nameIn, PROOF_MARK, promptOf, reads, reportsOf, settled, silence } from "./steps.ts";
import { askTextOf, checksReady, clearFailureOnStart, extraFor, isPickGoOn, markTypedReport, reaskIfMissing, skipLateDone } from "./typed-steps.ts";
import { filedMark, numberOf } from "./issue-end.ts";
import { createStepPr } from "./step-pr.ts";
import { createIssueWait } from "./issue-wait.ts";
import { createEnding } from "./ending.ts";
import { createRunEnd } from "./run-end.ts";
import { createTally } from "./tally.ts";
import { createLate, resumed } from "./usual.ts";
import { createParting } from "./parting.ts";
import { createEnded } from "./ended.ts";
import { accounted } from "./parts.ts";
import { answerTo, clearOf, commitStep as committed, joined, partsLine, revived, savedOf, spawnOf, split as splitPlan } from "./closing.ts";
import { panelOf, type Wait } from "./panel.ts";
import { brief, rowsOf } from "./rows.ts";
import { createVerify } from "./verify.ts";
import { holdsMerge, I_MERGED } from "./skip.ts";
import { arrivedAt, createSkipping } from "./ruling.ts";
import { createLanding, type PrFrame } from "./landing.ts";
import { createChanging, readied } from "./changing.ts";
import { createRestart } from "./restart.ts";
import { createInfer } from "./infer-kind.ts";
import { createPicking, typeNames } from "./pick.ts";
import { HumConfig as Config, type Kind } from "./schema.ts";
import type { Library, Pending, Proof, Run, Saved } from "./saved.ts";

export type { Library } from "./saved.ts";

export type { CiStart, Host, ReadyChange, StepSpawn, TodoText } from "./host.ts";

type Answer = { readonly text?: string; readonly choice?: string };

export type Report = { readonly deny: string } | { readonly done: true };

const branchOf = (todo: number): string => `hum/${todo}`;

export const createRuns = (host: Host, library: Library) => {
	const runs = new Map<number, Run>();
	const queue: number[] = [];
	const open = new Map<number, Wait>();
	const parked = new Map<number, Run>();
	const kindAsked = new Set<number>();
	const inferring = new Map<string, number>();
	const waiting = new Set<number>(), fronted = new Set<number>();
	const answered = new Map<number, { run: Run; go: () => Promise<void> }>();
	const chosen = new Map<number, Kind>();
	const onCi = new Map<number, { step: string; branch: string }>();
	const stoppedAt = new Map<number, number>(), deleting = new Set<number>(), paging = new Map<string, number>(), stopped = new Set<number>(), landed = new Set<number>(), unreviewed = new Set<number>(), through = new Map<number, Run>(), unmoved = new Map<number, Run>(), idle = new Set<number>();
	let starting = 0;

	const starts = (go: () => Promise<void>): Promise<void> => ((starting += 1), go().finally(() => (starting -= 1)));

	const lateness = createLate(runs, (id) => open.has(id) || idle.has(id) || waiting.has(id), () => tally.joined(), (kind) => nameOf(kind), () => redraw());

	const redraw = async (): Promise<void> => {
		if (host.show === undefined) return;

		const kept = host.stopped === undefined ? undefined : new Set(await host.stopped());

		if (kept !== undefined) for (const id of stopped) if (!kept.has(id)) stopped.delete(id);

		const ids = new Set([...stopped, ...landed, ...unreviewed, ...through.keys(), ...runs.keys(), ...parked.keys(), ...unmoved.keys(), ...onCi.keys(), ...kindAsked, ...queue]);
		await host.show(panelOf(await rowsOf(ids, { stopped, stoppedPr: tally.stoppedPr, stoppedAt, deleting, base: host.base, fixCap: shipped.maxFixRuns, landed, unreviewed, runs, parked, unmoved, ended: through, waiting, onCi, queue, open, idle, skipping: skipping.asking, tally: await tally.joined(), late: await lateness.take(), nameOf, types: accepted(library) ? typeNames(library) : undefined, kindAsked, needsPr: tally.needsPr, link: host.prLink }, host, (id) => (parked.get(id) ?? runs.get(id))?.branch ?? branchOf(id)), Date.now(), Object.fromEntries(paging)));
	};

	const nameOf = (kind: Kind): string => nameIn(library, kind);

	const tally = createTally(host, nameOf);

	const hold = async (id: number, run: Run, pending: Pending): Promise<void> => {
		run.pending = pending;

		if (!runs.has(id) && !parked.has(id)) parked.set(id, run);

		await persist(id);
	};

	const persist = async (id: number): Promise<void> => {
		const run = runs.get(id) ?? parked.get(id) ?? through.get(id);
		const wait = open.get(id);
		const ask = wait === undefined ? undefined : { text: wait.text, choices: wait.choices, cap: wait.cap };
		const ci = onCi.get(id);

		if (run?.talks === false) return;

		if (run !== undefined) await host.save?.(id, { run: { ...run, ...kindAndVersion(nameOf(run.kind)) }, ask, landed: landed.has(id) ? true : undefined, unreviewed: unreviewed.has(id) ? true : undefined });
		else if (ci !== undefined) await host.save?.(id, { ci });
		else if (kindAsked.has(id)) await host.save?.(id, { kindAsked: true, ask });
		else await host.save?.(id, landed.has(id) ? { landed: true } : unreviewed.has(id) ? { unreviewed: true } : stopped.has(id) ? { stopped: true, counted: tally.stopped(id), endedAt: stoppedAt.get(id) } : undefined);

		await redraw();
	};

	const show = async (id: number, run: Run | undefined, text: string, choices: readonly string[], cap?: Wait["cap"]): Promise<void> => {
		const todo = await host.todo(id);
		const steps = run === undefined ? [] : Object.keys(run.kind.machine.states);

		if (run !== undefined) run.askedAt ??= Date.now();
		open.set(id, { todo: id, title: todo.title, text, choices, steps, at: Math.max(0, steps.indexOf(run?.state ?? "")), step: run?.state ?? "", cap });
	};

	const ask = async (id: number, run: Run | undefined, text: string, choices: readonly string[], cap?: Wait["cap"]): Promise<void> => {
		await show(id, run, text, choices, cap);
		await persist(id);
		await host.ask({ id, text, choices });
		await redraw();
	};

	const close = async (id: number): Promise<void> => {
		resumed(runs.get(id) ?? parked.get(id));

		if (open.delete(id)) await redraw();
	};

	const config = library.config ?? Config.parse(shipped);
	const waitChecks = async (id: number, run: Run): Promise<void> => (Object.assign(run, { waitingChecks: true, agent: undefined }), parked.set(id, run), finish(id));
	const { runChecks, runProof } = createVerify(host, library, { branchOf, nameOf, config, park: (...a) => park(...a), waitChecks, advance: (...a) => advance(...a), ask: (...a) => ask(...a) });

	const continuing = new Map<number, Run>();

	const savedRun = (id: number): Promise<Run | undefined> => savedOf(host, library, id);

	const begin = async (id: number, run: Run, answer?: string): Promise<string | undefined> => {
		unmoved.delete(id);
		idle.delete(id);
		const node = run.kind.machine.states[run.state];

		if (node?.invoke?.src === "checks") return void (await runChecks(id, run));

		if ((node?.invoke?.src === "shows-bug" || node?.invoke?.src === "bug-gone") && host.runCheck !== undefined) return void (await runProof(id, run, node.invoke.src === "bug-gone"));

		await persist(id);

		const todo = await host.todo(id);
		const role = node?.invoke?.src ?? run.state;
		const branch = run.branch ?? branchOf(id);
		const choice = choiceOf(library.config ?? config, run, role);
		const marked = node?.meta?.issue === undefined ? "" : `\n\nPut the line "${filedMark(id)}" in the body of the Issue you file.`;
		const params = spawnOf(`${await promptOf(host, library, todo, role, reportsOf(run), run.handed, await extraFor(host, run, role, branch))}${marked}`, choice, { id, run, role, answer, name: agentName(todo, run), group: groupOf(todo, wholeOf(id, parked, runs)), branch, parts: partsLine(run, (part) => (through.get(part) ?? parked.get(part) ?? runs.get(part))?.pr?.number) });
		const earlier = run.last;

		await host.worktree?.(params.worktree.branch);

		if (earlier !== undefined) await host.stop?.(earlier);

		const started = await startedOn(host, id, choice, params);

		if ("refused" in started) return void (await park(id, run, "stuck", `The Agent of ${run.state} did not start: ${started.refused} Run again, or stop?`, ["Run again", "Stop"], undefined, `the Agent did not start: ${started.refused}`));

		clearFailureOnStart(run, role);

		return started.id;
	};

	const guarded = async (id: number, run: Run, go: () => Promise<void>): Promise<boolean> => {
		try {
			await go();

			return true;
		} catch (error) {
			const said = error instanceof Error ? error.message : String(error);

			if (landed.delete(id)) through.delete(id);

			unmoved.delete(id);
			Object.assign(run, { agent: undefined, unreported: undefined, moving: true });
			await park(id, run, "stuck", `The step ${run.state} stopped on an error: ${said}. Run again, or stop?`, ["Run again", "Stop"], undefined, `${run.state} failed: ${brief(said)}`);

			return false;
		}
	};

	const startStep = async (id: number, run: Run, answer?: string): Promise<void> => {
		let agent: string | undefined;
		const src = run.kind.machine.states[run.state]?.invoke?.src;
		const meta = run.kind.machine.states[run.state]?.meta;

		if (src === "build") await readied(host, run);

		if (meta?.github === true && run.issue !== undefined) return void (await guarded(id, run, () => issueWait.hold(id, run)));

		if (meta?.issue !== undefined && run.issue === undefined) {
			const filed = await host.issueFiled?.(id);

			if (filed !== undefined) return void (await guarded(id, run, async () => ((await issueWait.recorded(id, run, filed)) ? undefined : advance(id, run, nextStep(run.kind, run.state, "done", reads(run))))));
		}

		if (src === "split" || src === "parts") return void (await guarded(id, run, () => (src === "split" ? splitPlan(host, { park, persist, wait }, id, run) : joined(host, { branchOf, moveOn }, id, run))));

		if (!(await guarded(id, run, async () => void (agent = await begin(id, run, answer)))) || agent === undefined) return;

		Object.assign(run, { agent, last: agent, agents: { ...run.agents, [run.state]: agent } });

		if ((run.kind.machine.states[run.state]?.invoke?.src ?? run.state) === "fix") run.fixRuns.push(run.log.length);
		run.log.push("run");
		await persist(id);
	};

	const { picking, picked, chose, kindAnswered } = createPicking({ host, library, chosen, kindAsked, queue, holders: [parked, runs], nameOf, ask: (...a) => ask(...a), settle: () => settle() });
	const { infer, inferred } = createInfer(host, library, { inferring, kindAsked, chosen, queue, parked, runs, branchOf, ask: (...a) => ask(...a), redraw, settle: () => settle() });

	const front = (id: number): void => {
		const at = queue.indexOf(id);

		if (at >= 0) queue.splice(at, 1);

		queue.unshift(id);
		fronted.add(id);
	};

	const inListOrder = async (): Promise<void> => {
		const order = (await host.order?.()) ?? [];
		const rank = (id: number): number => (fronted.has(id) ? -1 : order.includes(id) ? order.indexOf(id) : order.length);

		queue.sort((a, b) => rank(a) - rank(b));
	};

	const settle = async (): Promise<void> => {
		const { todosAtOnce } = await host.settings();

		while (queue.length > 0 && runs.size + starting < todosAtOnce) {
			await inListOrder();

			const id = queue[0];

			if (id === undefined) break;

			queue.shift();
			fronted.delete(id);

			const resume = answered.get(id);

			if (resume !== undefined) {
				resume.run.pending = undefined;
				answered.delete(id);
				parked.delete(id);
				runs.set(id, resume.run);
				await starts(() => resume.go());

				continue;
			}

			const continued = continuing.get(id);

			if (continued !== undefined) {
				continuing.delete(id);
				continued.pending = undefined;
				parked.delete(id);
				runs.set(id, continued);
				await starts(() => startStep(id, continued));

				continue;
			}

			const todo = await host.todo(id);

			if (await picking(id)) continue;

			const setting = accepted(library) ? undefined : (await host.settings()).defaultKind;
			const named = declaredKind(`${todo.title}\n${todo.body}`) ?? takenKind(setting);
			const kind = chosen.get(id) ?? (named === undefined ? undefined : library.kinds[named]);

			chosen.delete(id);
			parked.delete(id);

			if (kind === undefined && named === undefined && setting === "Infer") {
				await infer(id, todo);

				continue;
			}

			if (kind === undefined) {
				kindAsked.add(id);
				await ask(id, undefined, "Which kind of work is this?", Object.keys(library.kinds));

				continue;
			}

			const run: Run = { kind, state: kind.machine.initial, talks: true, log: [], fixRuns: [] };

			Object.assign(run, picked(id));

			if (isClear(todo.body)) Object.assign(run, clearOf(kind));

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
			await starts(() => startStep(id, run));
		}
	};

	const release = async (): Promise<void> => {
		for (const id of [...waiting]) {
			if (!open.has(id) && accounted(parked.get(id)?.parts, landed, unreviewed) && (await host.todo(id)).blocked !== true && waiting.delete(id)) parting.wake(id);
		}
	};

	const finish = async (id: number): Promise<void> => {
		runs.delete(id);
		await persist(id);
		await settle();
	};

	const park = async (id: number, run: Run, held: "stuck" | "cap", text: string, choices: readonly string[], cap?: Wait["cap"], why?: string): Promise<void> => {
		run.held = held;
		run.why = why;
		parked.set(id, run);
		await ask(id, run, text, choices, cap);

		return finish(id);
	};

	const parting = createParting(host, { parked, continuing, queue, waiting, open, stopped, landed, unreviewed, branchOf, persist, finish, release, settle, ask, stop: (id) => stop(id), halted: (id) => api.halted(id), returned: (id) => api.returned(id) });
	const { wait, haltParts, partsCheck, partAnswered } = parting;

	const issueWait = createIssueWait(host, { parked, persist, finish, ended: (...a) => conclude(...a), park: (...a) => park(...a) });
	const { follow, conclude, openPr } = createEnding(host, { stoppedPr: tally.stoppedPr, parked, runs, through, landed, unreviewed, persist, settle, finish, release, hasWaiting: () => waiting.size > 0, count: tally.ended });

	const holdMerge = async (id: number, run: Run, text: string): Promise<void> => {
		Object.assign(run, { held: undefined, why: undefined });
		parked.set(id, run);
		await ask(id, run, text, [I_MERGED]);

		return finish(id);
	};

	const landing = createLanding(host, {
		follow,
		place: (id, run, go, retry) => resume(id, run, go, { retry }),
		asked: (id) => open.has(id) || answered.has(id) || runs.has(id),
		ended: conclude,
		reviewCheck: config.reviewCheck,
		hold: holdMerge,
		branchOf: (id, run) => run.branch ?? branchOf(id),
		persist,
		advance: (...move) => advance(...move),
		stick: (id, run, text, again, why) => park(id, run, "stuck", text, [again, "Stop"], undefined, why),
	});

	const skipping = createSkipping({ host, reviewCheck: config.reviewCheck, get: (id) => runs.get(id) ?? parked.get(id), persist, redraw, arm: (id, run) => landing.arm(id, run), stillOpen: holdMerge, merged: async (id, run, number, head) => (await close(id), landing.heard(id, run, { number, head, state: "merged", approved: false, passed: [], failed: [], changes: [] })) });

	const stepPrs = createStepPr(host, { parked, persist, finish, branchOf: (id, run) => run.branch ?? branchOf(id), resume: (...a) => resume(...a), advance: (...a) => advance(...a), stands: tally.stands, redraw, reviewCheck: config.reviewCheck });

	const stop = async (id: number): Promise<void> => {
		await openPr(id, parked.get(id));
		parked.delete(id);
		await persist(id);
		await host.handToUser(id);
		await host.hideAll?.(String(id));
		stopped.add(id);
		await persist(id);
		await settle();
	};

	const end = createRunEnd(host, { park, finish, release, partsCheck, branchOf, unmoved, waiting, landed, unreviewed, through, count: tally.ended, nameOf, keep: (...a) => changing.keeping(...a) });
	const changing = createChanging({ host, library, runs, parked, unmoved, idle, landed, unreviewed, open, nameOf, close, persist, finish, starts, startStep, heard: (...a) => landing.heard(...a), ask: (id, run, text, choices) => ask(id, run, text, choices), end });

	const reaskDraft = (id: number, run: Run): Promise<boolean> => reaskIfMissing(host, { close, parked, runs, startStep }, id, run);

	const moveOn = async (id: number, run: Run, arrived: string | undefined, agent?: string, answer?: string): Promise<void> => {
		const to = (noteReply(run, answer), await arrivedAt(host, id, run, arrived));

		const via: string[] = [];
		const { next, skipped } = skipLateDone(run, to, via);

		if (to === undefined || next === undefined) return end(id, run, undefined);

		enter(run, run.state, skipped ? [next] : [to, ...via]);

		const interaction = interactionOf(run.kind, next);

		if (interaction !== undefined) {
			run.state = next;

			if (next === "pick" && (await reaskDraft(id, run))) return;

			run.waiting = agent;
			parked.set(id, run);
			await ask(id, run, askTextOf(run, next, interaction.label), interaction.choices?.map((c) => c.label) ?? []);

			return finish(id);
		}

		if (run.kind.machine.states[next]?.invoke === undefined) {
			if (run.talks && run.kind.machine.states[next]?.on?.merged !== undefined && host.land !== undefined) return landing.merge(id, run, next);

			return end(id, run, next);
		}

		run.state = next;

		if (run.kind.machine.states[next]?.invoke?.src === "split") return splitPlan(host, { park, persist, wait }, id, run);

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

	const advance = async (id: number, run: Run, to: string | undefined, agent?: string, answer?: string): Promise<void> => void (await guarded(id, run, async () => {
		const wasBuild = run.kind.machine.states[run.state]?.invoke?.src === "build";
		await landing.built(id, run, to);
		await moveOn(id, run, wasBuild ? to : await landing.recheck(id, run, to), agent, answer);
	}));

	const rerun = async (id: number, run: Run): Promise<void> => {
		const node = run.kind.machine.states[run.state];

		void (await guarded(id, run, () => {
			if (node?.invoke?.src === "split") return splitPlan(host, { park, persist, wait }, id, run);

			if (node?.invoke !== undefined) return startStep(id, run);

			if (run.talks && node?.on?.merged !== undefined && host.land !== undefined) return landing.merge(id, run, run.state);

			return end(id, run, run.state);
		}));
	};

	const retryOf = (id: number, run: Run, picked: string): (() => Promise<void>) | undefined => {
		const retry = landing.retryOf(id, run, picked);

		return retry === undefined ? undefined : async () => void (await guarded(id, run, retry));
	};

	const tracked = (id: number): boolean => runs.has(id) || parked.has(id) || onCi.has(id) || kindAsked.has(id) || [...inferring.values()].includes(id) || waiting.has(id) || queue.includes(id) || unmoved.has(id);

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

	const redo = async (id: number, run: Run): Promise<void> => {
		await hold(id, run, { again: "continue" });
		continuing.set(id, run);
		front(id);
	};

	const { take } = createRestart(host, library, {
		state: { runs, parked, answered, continuing, chosen, kindAsked, onCi, queue, waiting },
		show,
		guarded,
		persist,
		rerun,
		retryOf,
		advance,
		unreportedStop: (...a) => unreportedStop(...a),
		strand: (...a) => strand(...a),
		reaskDraft,
		startStep,
		starts,
	});

	const applied = new Map<"go", (id: number, answer: Answer) => Promise<void>>();

	const strand = async (id: number, run: Run, cause: string): Promise<void> => {
		run.agent = undefined;

		if (run.kind.machine.states.stuck !== undefined) enter(run, run.state, ["stuck"]);

		return park(id, run, "stuck", `The Agent of ${run.state} ended (${cause}) before the step finished. Restart, or stop?`, ["Restart", "Stop"], undefined, `the Agent ended: ${cause}`);
	};

	const commitStep = (id: number, run: Run): Promise<boolean> =>
		committed(host, { branchOf: (todo, of) => of.branch ?? branchOf(todo), stick: async (todo, of, why) => void (Object.assign(of, { agent: undefined, held: "stuck", why }), parked.set(todo, of), await show(todo, of, "", ["Restart", "Stop"]), await finish(todo)) }, id, run);

	const running = async (agent: string) => ((await inferred(agent)) ? undefined : [...runs].find(([, run]) => run.agent === agent));

	const unreportedStop = async (id: number, run: Run, quiet?: ReturnType<typeof silence>): Promise<void> => {
		run.unreported = quiet !== undefined && (!quiet.late || talksAt(run.kind, run.state)) ? [] : finishing(run);
		parked.set(id, run);
		await ask(id, run, `The Agent of ${run.state} ${quiet === undefined ? "stopped without reporting how the step went." : `is silent: ${quiet.why}. Run again, or stop?`}`, quiet === undefined ? [...run.unreported, "Run again", "Stop"] : ["Run again", "Stop", ...run.unreported]);

		return finish(id);
	};

	const resume = async (id: number, run: Run, go: () => Promise<void>, pending: Pending): Promise<void> => {
		if (runs.size + starting >= (await host.settings()).todosAtOnce) return void (await hold(id, run, pending), answered.set(id, { run, go }), queue.push(id), await redraw());

		parked.delete(id);
		runs.set(id, run);

		return go();
	};

	const ended = async (agent: string, result: "done" | "error", committed = false): Promise<void> => {
		if (await inferred(agent)) return;

		const found = [...runs].find(([, run]) => run.agent === agent);

		if (found === undefined) return;

		const [id, run] = found;

		if (!committed && !(await commitStep(id, run))) return;

		if (result === "done" && run.talks && !talksAt(run.kind, run.state)) return unreportedStop(id, run);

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

	const dropped = async (id: number, user = false): Promise<void> => {
		queue.splice(0, queue.length, ...queue.filter((queued) => queued !== id));

		for (const held of [answered, fronted, onCi, waiting, kindAsked, chosen, parked, through, unmoved]) held.delete(id);

		if (user || !open.has(id)) await host.hideAll?.(String(id));

		await close(id);
		await (runs.has(id) ? finish(id) : persist(id));
	};

	const endings = createEnded(host, { landed, unreviewed, through, stopped, stoppedAt, deleting, paging, redraw });

	const api = {
		restore: async (): Promise<void> => {
			const ids = (await host.owned?.()) ?? [];
			const fresh: number[] = [];

			for (const id of (await host.stopped?.()) ?? []) await endings.keep(id);

			for (const [ended, into] of [[host.landed, landed], [host.unreviewed, unreviewed]] as const) {
				for (const id of (await ended?.()) ?? []) {
					const run = await savedRun(id);

					into.add(id);

					if (run !== undefined) through.set(id, run);
				}
			}

			const closed: [number, NonNullable<Saved["ask"]>][] = [];

			for (const id of ids) {
				const saved = await host.load?.(id);

				if (tracked(id)) continue;

				if (!(await take(id, saved))) fresh.push(id);
				else if (saved?.ask !== undefined && saved.run !== undefined) closed.push([id, saved.ask]);
			}

			for (const id of (await host.asking?.()) ?? []) {
				const saved = await host.load?.(id);

				if (!tracked(id) && saved?.ask !== undefined && saved.run !== undefined && !stopped.has(id)) await take(id, saved);
			}

			await partsCheck();
			await release();

			for (const [id, ask] of closed) {
				const said = await answerTo(host, id, ask);

				if (said !== undefined) await applied.get("go")?.(id, said);
			}

			for (const id of fresh) await own(id);

			await settle();
			await redraw();
		},

		pr: async (id: number, frame: PrFrame): Promise<void> => {
			let run = parked.get(id) ?? runs.get(id);
			const over = frame.state === "merged" || frame.state === "closed";

			if (over) run ??= await savedRun(id);

			if (run === undefined) return;

			if (run.pr === undefined && run.held === "stuck" && run.why === `pull request #${frame.number} is open, waiting for its checks`) {
				run.pr = { number: frame.number };
				await Promise.all([close(id), host.takeBack?.(id)]);
				run.held = undefined;
				run.why = undefined;
			}

			if (run.stepPr?.number === frame.number) return stepPrs.heard(id, run, frame);

			if (run.pr === undefined || run.pr.number !== frame.number) return;

			if (frame.approved) await skipping.approved(id, run, over);

			if (run.pr.foreign === true) return tally.stands(run.pr, frame) ? redraw() : undefined;

			if (over) {
				await close(id);

				if (run.agent !== undefined) await host.stop?.(run.agent);

				run.agent = undefined;
				run.waitingChecks = undefined;
				runs.delete(id);
				queue.splice(0, queue.length, ...queue.filter((queued) => queued !== id));
				answered.delete(id);
			} else {
				if (tally.stands(run.pr, frame)) await redraw();

				const checked = await checksReady(host, run, frame);

				if (checked === "pass") return void (await resume(id, run, () => advance(id, run, nextStep(run.kind, run.state, "done", reads(run))), { event: "done" }));

				if (checked === "wait") return;

				if (runs.has(id) || answered.has(id) || run.held !== undefined && !open.has(id)) return;
			}

			await landing.heard(id, run, frame);
		},

		step: async ({ todo: id, step, branch, answer }: CiStart): Promise<void> => {
			const todo = await host.todo(id);
			const named = declaredKind(`${todo.title}\n${todo.body}`) ?? takenKind(accepted(library) ? undefined : (await host.settings()).defaultKind);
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

		ready: async (change: ReadyChange): Promise<void> => {
			const { number } = await host.openPr(change);

			await host.armAutoMerge(number);
		},

		owned: own,

		unblocked: async (id: number): Promise<void> => {
			if (open.has(id)) return;

			if (!waiting.delete(id)) {
				if (runs.has(id) || queue.includes(id)) return;

				if ((await host.todo(id)).blocked === true) {
					waiting.add(id);

					return;
				}
			}

			parting.wake(id);
			await settle();
			await redraw();
		},

		ended,

		idle: async (agent: string): Promise<void> => {
			const found = await running(agent);

			if (found === undefined) return;

			if (talksAt(found[1].kind, found[1].state)) return void idle.add(found[0]), redraw();

			if (found[1].talks) return unreportedStop(found[0], found[1]);

			if (!(await commitStep(found[0], found[1]))) return;

			return ended(agent, "done", true);
		},

		stalled: async (agent: string, cause: Parameters<typeof silence>[0], waitingOn: readonly string[] = []): Promise<void> => {
			const found = await running(agent);

			if (found !== undefined) return unreportedStop(found[0], found[1], silence(cause, waitingOn));
		},

		reported: async ({ agent, event, check, note, issue, file }: { agent?: string; event: string; check?: string; note?: string; issue?: string; file?: string }): Promise<Report> => {
			if (agent === undefined) return { deny: "the report names no Agent; the roundup tool names the caller, and `rup hum step-ended` needs --agent" };

			const found = [...runs].find(([, run]) => run.agent === agent) ?? [...parked].find(([, run]) => run.agent === agent && run.unreported !== undefined && run.held === undefined);

			if (found === undefined) return { deny: "no Todo's current step is run by this Agent, so the report changes nothing" };

			const [id, run] = found;
			const refused = refusal(run.state, reportsOf(run), event, note);

			if (refused !== undefined) return { deny: refused };

			if (!(await commitStep(id, run))) return { done: true };

			if (check !== undefined) run.check = check;

			if (event === "approve" && run.kind.machine.states[run.state]?.invoke?.src === "review") run.approved = await host.patchId?.(run.branch ?? branchOf(id));
			await markTypedReport(host, run, run.branch ?? branchOf(id), event, file);

			await guarded(id, run, async () => {
				if (check !== undefined && run.kind.machine.states[run.state]?.invoke?.src === "repro") {
					const repro = await host.repro?.(run.branch ?? branchOf(id));

					if (repro !== undefined) {
						run.proof = { check, ...repro };
						await host.comment?.(id, PROOF_MARK + JSON.stringify(run.proof));
					}
				}

				const held = parked.get(id) === run;

				Object.assign(run, { agent: undefined, unreported: undefined, handed: handing(run, { note, issue, file }) });

				if (held) await Promise.all([close(id), host.takeBack?.(id)]);

				const filed = numberOf(issue);

				if (filed !== undefined && (await issueWait.recorded(id, run, filed))) return;

				if (event === "done" && stepPrs.lands(run)) return stepPrs.open(id, run);

				const go = () => advance(id, run, nextStep(run.kind, run.state, event, reads(run)), agent);

				await (held ? resume(id, run, go, { event }) : go());
			});

			return { done: true };
		},

		check: (id: number): string | undefined => (runs.get(id) ?? parked.get(id))?.check,

		proof: (id: number): Proof | undefined => (runs.get(id) ?? parked.get(id))?.proof,

		reply: async (id: number, answer: Answer): Promise<void> => {
			const ci = onCi.get(id);

			if (ci !== undefined && host.startCi !== undefined) {
				await close(id);
				await host.startCi({ todo: id, ...ci, answer: answer.choice ?? answer.text ?? "" });

				return;
			}

			if (await changing.taken(id, answer)) return;

			const run = runs.get(id) ?? parked.get(id);
			const interaction = run && interactionOf(run.kind, run.state);

			if (run !== undefined && answer.choice === I_MERGED && holdsMerge(run)) return skipping.mergedByUser(id, run);

			if (answer.choice === "Start next" && queue.includes(id)) {
				front(id);
				await settle();

				return redraw();
			}

			const asked = open.get(id);

			await close(id);

			if (run === undefined) return kindAnswered(id, answer.choice ?? answer.text ?? "", asked?.text);

			if (run.partAsk !== undefined) return partAnswered(id, run, answer.choice ?? answer.text ?? "");

			if (run.held !== undefined) {
				const held = run.held;
				const picked = answer.choice ?? answer.text ?? "";
				const choices = asked?.choices ?? ["Run again", "Stop"];

				if (picked === "Stop") return stop(id);

				if (!choices.includes(picked)) return ask(id, run, asked?.text || `${choices.join(", or ").toLowerCase()}?`, choices, asked?.cap);

				const rerunning = run.moving === true && picked === "Run again";

				run.held = run.moving = undefined;

				const retry = rerunning ? () => rerun(id, run) : retryOf(id, run, picked);

				if (retry !== undefined) {
					run.log.push("answered");
					await hold(id, run, rerunning ? { again: "step" } : { retry: picked });
					answered.set(id, { run, go: retry });
					front(id);
					await redraw();

					return settle();
				}

				parked.delete(id);

				if (picked === "Restart") {
					await redo(id, run);

					return settle();
				}

				if (held === "stuck") {
					await hold(id, run, { again: "fresh" });
					chosen.set(id, run.kind);
					front(id);

					return settle();
				}

				run.log.push("answered");

				if (runs.size + starting >= (await host.settings()).todosAtOnce) return redo(id, run);

				runs.set(id, run);

				return startStep(id, run);
			}

			if (run.unreported !== undefined && parked.get(id) === run) {
				const picked = answer.choice ?? answer.text ?? "";
				const finished = run.unreported;

				if (picked === "Stop") {
					if (run.agent !== undefined) await host.stop?.(run.agent);

					run.agent = run.unreported = undefined;

					return stop(id);
				}

				if (picked === "Run again") {
					run.agent = run.unreported = undefined;
					await redo(id, run);

					return settle();
				}

				if (!finished.includes(picked)) return ask(id, run, asked?.text ?? "", asked?.choices ?? [...finished, "Run again", "Stop"]);

				run.unreported = undefined;

				if (!(await commitStep(id, run))) return;

				const to = nextStep(run.kind, run.state, picked === FINISHED ? "done" : picked, reads(run));

				run.agent = undefined;
				run.log.push("answered");

				return resume(id, run, () => advance(id, run, to), { event: picked === FINISHED ? "done" : picked });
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

			if (isPickGoOn(run, event) && (await reaskDraft(id, run))) return;

			if (event === "owner-approved") run.approved = await host.patchId?.(run.branch ?? branchOf(id));

			const said = answer.choice ?? answer.text ?? "";
			const living = run.waiting !== undefined && (await host.has(run.waiting));

			if (living && run.waiting !== undefined) await host.send(run.waiting, said);

			run.waiting = undefined;
			run.log.push("answered");

			const go = () => advance(id, run, next, undefined, living ? undefined : said);

			return resume(id, run, go, living ? { event: event ?? "" } : { event: event ?? "", said });
		},

		...skipping,

		halted: async (id: number): Promise<void> => {
			const held = runs.get(id) ?? parked.get(id);
			const agent = held?.agent;

			if (agent !== undefined) await host.stop?.(agent);

			await openPr(id, held);

			if (held !== undefined) await tally.dropped(id, held);

			await dropped(id, true);
			await host.handToUser(id);
			stopped.add(id);
			stoppedAt.set(id, Date.now());
			await persist(id);
			await haltParts(held);
			await partsCheck();
		},

		returned: async (id: number): Promise<void> => {
			await tally.given(id);
			stopped.delete(id);
			stoppedAt.delete(id);
			await host.save?.(id, undefined);
			await host.parts?.own(id);
			await redraw();
		},

		...endings,

		dropped,
		late: lateness.check,
		sweep: async (): Promise<void> => {
			for (const id of (await host.gone?.([...new Set([...runs.keys(), ...parked.keys(), ...unmoved.keys()])].filter((held) => !open.has(held)))) ?? []) await dropped(id);

			await partsCheck();
			await release();
			await issueWait.tick();
		},
	};

	const answeredTo = async (id: number, answer: Answer): Promise<void> => {
		const run = runs.get(id) ?? parked.get(id);

		if (run === undefined) return api.reply(id, answer);

		await guarded(id, run, () => api.reply(id, answer));
	};

	applied.set("go", answeredTo);

	return { ...api, answered: answeredTo };
};
