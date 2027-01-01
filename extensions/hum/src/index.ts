import { type Accepted, createTypes } from "./types.ts";
import type { Choose } from "../../../packages/contracts/generated/choose/Choose";
import type { ChooseParams } from "../../../packages/contracts/generated/choose/ChooseParams";
import type { HistoryAsk } from "../../../packages/contracts/generated/history/HistoryAsk";
import type { HistoryRead } from "../../../packages/contracts/generated/history/HistoryRead";
import { giveWay, type Reads } from "./audit/read.ts";
import type { StallCause } from "../../../packages/contracts/generated/extension_stall/StallCause";
import { existsSync, mkdirSync, mkdtempSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, isAbsolute, join } from "node:path";
import { createRuns, type Host, type Library, type ReadyChange, type Report, type StepSpawn, type TodoText, type CiStart } from "./run.ts";
import type { Saved } from "./saved.ts";
import type { PrReport } from "../../../packages/contracts/generated/extension_pr/PrReport";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { execFile, execFileSync } from "node:child_process";
import { promisify } from "node:util";
import { labelsFor } from "./labels.ts";
import { runCheck } from "./checks.ts";
import { bringBase, pushBase, syncBase } from "./base.ts";
import { readChange } from "./change.ts";
import * as z from "zod";
import { LandArgs, landOnRunner } from "./ci-land.ts";
import { HumConfig, Kind } from "./schema.ts";
import { watchLibrary } from "./library.ts";
import { askIssues, filedMark } from "./issue-end.ts";
import { createIntake, pollEvery, type Gh, type Intake } from "./intake.ts";
import { createLearn, type Learn, type Looked } from "./learn.ts";
import { createSetup, RECORD } from "./setup.ts";
import { readGithub } from "./audit/github.ts";
import { createPage } from "./setup-page.ts";
import { audit } from "./audit/index.ts";
import type { Audit } from "./audit/types.ts";
import shipped from "../defaults/hum.json" with { type: "json" };

const SettingArgs = z.object({ value: z.string() });

type Found = { readonly found: Audit };

type Dollar = {
	readonly todos: {
		get(p: { id: number }): Promise<TodoText>;
		list(): Promise<readonly { id: number; done: boolean; owner: { id: string } | null }[]>;
		comments(p: { id: number }): Promise<readonly { author: { id: string }; body: string }[]>;
		ask(p: { id: number; text: string; choices: readonly string[] }): Promise<object>;
		answer(p: { id: number; text: string }): Promise<object>;
		delete(p: { operation: string; ids: number[] }): Promise<object>;
		complete(p: { id: number }): Promise<object>;
		setBlockers(p: { id: number; blockers: number[] }): Promise<object>;
		comment(p: { id: number; body: string }): Promise<object>;
		assign(p: { id: number; owner: { kind: "user" | "ext"; id: string; parent: null } }): Promise<object>;
		create(p: { title: string; body: string; blockers: number[] }): Promise<{ id: number }>;
		update(p: { id: number; title: null; body: null; pr: number; pr_closes?: boolean }): Promise<object>;
	};
	readonly daemon: { ping(): Promise<{ project: string }> };
	readonly project: { get(): Promise<{ worktrees: { on: boolean; check: string | null } }> };
	readonly messages: { send(p: { to: string; kind: "note"; body: string }): Promise<object> };
	readonly pads: { read(p: { name: string }): Promise<{ text: string }> };
	readonly agents: {
		spawn(p: Partial<StepSpawn> & { prompt: string; cwd: string; engine?: string; visibility?: "shown" }): Promise<{ id: string }>;
		land(p: { id: string }): Promise<object>;
		setVisibility?(p: { id: string; visibility: "internal" }): Promise<object>;
		stop?(p: { id: string }): Promise<object>;
	};
	readonly store: { get(p: { key: string }): Promise<Saved | Intake | Accepted | Found | LookedRecord | true | null>; set(p: { key: string; value: Saved | Intake | Accepted | Found | LookedRecord | true | null }): Promise<object> };
	readonly rail: { tree(): Promise<readonly { id: string; kind: string; name: string; parent?: string | null; status?: { kind: string } | null; ended_by?: string }[]> };
	readonly settings: { get(): Promise<{ todosAtOnce: number; runCap: number; runsOn?: string; githubIntake?: boolean }>; set(p: { name: "runsOn" | "defaultKind"; value: string }): Promise<object> };
	readonly ci: { start(p: CiStart): Promise<object> };
	readonly history?: { read(p: { before?: number | undefined; since?: number | undefined; todo?: number | undefined; limit: number }): Promise<HistoryRead> };
	readonly models?: { choose(p: ChooseParams): Promise<Choose>; list?(): Promise<{ readonly engines: readonly { readonly id: string; readonly label: string; readonly models: readonly { readonly id: string; readonly label: string }[] }[] }> };
	readonly github: {
		prCreate(p: { head: string; base: string; title: string; body: string; labels: readonly string[] }): Promise<{ number: number; missingLabels: readonly string[] }>;
		branchRules(p: { branch: string }): Promise<{ requiresPr: boolean; requiredChecks?: readonly string[] }>;
		prAutoMerge(p: { number: number }): Promise<object>;
	};
};

type TodoFrame = { readonly id: number; readonly event: string; readonly answer?: string | null; readonly ready?: ReadyChange; readonly pr?: PrReport | null };

type CiStepArgs = { readonly todo: { readonly id: number }; readonly step: string; readonly branch: string; readonly answer?: string };

type Hello = { readonly granted: readonly string[] };

type StepEndedArgs = { readonly event: string; readonly agent?: string; readonly check?: string; readonly note?: string; readonly issue?: string; readonly file?: string };

type ClickFrame = { readonly action: string; readonly args: { readonly todo?: number; readonly type?: string; readonly value?: string; readonly step?: string; readonly group?: string }; readonly inputs?: Readonly<Record<string, string>> };

type AskFrame = { readonly text: string; readonly item?: string | null };

type AgentFrame = { readonly event: string; readonly agent: string; readonly result: "done" | "error"; readonly cause?: StallCause | null; readonly waitingOn?: readonly string[] };

type On = {
	show(panel: Panel): Promise<void>;
	<Args>(event: "action", spec: { name: string; label: string }, hook: (dollar: Dollar, request: { args: Args }) => Promise<void | Report>): object;
	(event: "click", hook: (dollar: Dollar, frame: ClickFrame) => Promise<void>): object;
	(event: "ask", hook: (dollar: Dollar, frame: AskFrame) => Promise<void>): object;
	(event: "todo", hook: (dollar: Dollar, frame: TodoFrame) => Promise<void>): object;
	(event: "agent", hook: (dollar: Dollar, frame: AgentFrame) => Promise<void>): object;
};

const SELF = "ext:hum";

const worktreeOf = (project: string, branch: string): string => {
	const listed = execFileSync("git", ["worktree", "list", "--porcelain"], { cwd: project, encoding: "utf8" });
	const block = listed.split("\n\n").find((entry) => entry.split("\n").includes(`branch refs/heads/${branch}`));
	const path = block?.split("\n")[0]?.replace(/^worktree /, "");

	if (path === undefined) throw new Error(`no Worktree on ${branch}`);

	return path;
};

export const makeWorktree = (project: string, branch: string): void => {
	if (!existsSync(join(project, ".git"))) return;

	try {
		worktreeOf(project, branch);

		return;
	} catch {
		const dir = join(dirname(project), `${basename(project)}-worktrees`, branch.replace(/\//g, "-"));
		const known = execFileSync("git", ["branch", "--list", branch], { cwd: project, encoding: "utf8" }).trim() !== "";

		execFileSync("git", known ? ["worktree", "add", dir, branch] : ["worktree", "add", "-b", branch, dir], { cwd: project });
	}
};

const git = (args: readonly string[], cwd: string): string => execFileSync("git", [...args], { cwd, encoding: "utf8" }).trim();

export const unlandedFiles = (cwd: string): string[] => {
	const entries = execFileSync("git", ["status", "--porcelain", "-z"], { cwd, encoding: "utf8" }).split("\0");
	const files: string[] = [];

	for (let at = 0; at < entries.length; at++) {
		const entry = entries[at] ?? "";

		if (entry === "") continue;

		files.push(entry.slice(3));

		if (/[RC]/.test(entry.slice(0, 2))) at++;
	}

	return files;
};

const baseBranch = (project: string): string => git(["rev-parse", "--abbrev-ref", "HEAD"], project);

const named = (cwd: string): boolean => {
	try {
		return git(["config", "user.email"], cwd).length > 0;
	} catch {
		return false;
	}
};

const commitAll = (cwd: string, message: string): void => {
	git(["add", "-A"], cwd);

	if (git(["status", "--porcelain"], cwd) === "") return;

	const unnamed = !named(cwd);

	git([...(unnamed ? ["-c", "user.name=hum", "-c", "user.email=hum@roundup.invalid"] : []), "commit", "-m", message], cwd);
};

const contentIds = (cwd: string, paths: readonly string[]): Record<string, string> =>
	Object.fromEntries(paths.map((path) => [path, existsSync(join(cwd, path)) ? execFileSync("git", ["hash-object", path], { cwd, encoding: "utf8" }).trim() : ""]));

const runAt = async (command: string, cwd: string, commit: string) => {
	const dir = mkdtempSync(join(tmpdir(), "hum-proof-"));

	execFileSync("git", ["worktree", "add", "--detach", dir, commit], { cwd });

	try {
		return await runCheck(command, dir);
	} finally {
		execFileSync("git", ["worktree", "remove", "--force", dir], { cwd });
	}
};

const INTAKE = "intake";

const HAD_TODO = "had-todo";

const FOUND = "audit-result";

const LOOKED = "looked";

type LookedRecord = { readonly looked: Looked };

const TALLY = "tally";

const run = promisify(execFile);

const ghIn = (cwd: string): Gh => async (args) => (await run("gh", [...args], { cwd })).stdout;

const POLL_MS = 60_000;

const runKey = (id: number): string => `run:${id}`;

export type Mirror = { readonly asked: (id: number, text: string, choices: readonly string[]) => Promise<void>; readonly closes: (id: number) => Promise<string | undefined> };

export const auditReads = ($: Dollar, history: Dollar["history"]): Reads => {
	const { models } = $;

	if (history === undefined || models === undefined) throw new Error("history is not allowed");

	return {
		asks: (params) => history.read(params),
		choose: (params) => models.choose(params),
		gh: async (args) => ghIn((await $.daemon.ping()).project)(args),
		reviewCheck: shipped.reviewCheck,
		giveWay,
	};
};

export const hostOf = (on: On, $: Dollar, mirror?: Mirror, over: (panel: Panel) => Promise<Panel> = async (panel) => panel, learn?: Learn): Host => {
	const project = async (): Promise<string> => (await $.daemon.ping()).project;

	const load = async (id: number): Promise<Saved | undefined> => {
		const kept = await $.store.get({ key: runKey(id) });

		return kept === true || kept === null || "links" in kept || "types" in kept || "examples" in kept || "found" in kept || "looked" in kept ? undefined : kept;
	};

	const doneWith = async (keeps: (saved: Saved) => boolean): Promise<number[]> => {
		const done = (await $.todos.list()).filter((todo) => todo.owner?.id === SELF && todo.done);
		const kept = await Promise.all(done.map(async (todo) => ({ id: todo.id, saved: await load(todo.id) })));

		return kept.filter(({ saved }) => saved !== undefined && keeps(saved)).map(({ id }) => id);
	};

	return {
	todo: (id) => $.todos.get({ id }),
	order: async () => (await $.todos.list()).map((todo) => todo.id),
	owned: async () => (await $.todos.list()).filter((todo) => todo.owner?.id === SELF && !todo.done).map((todo) => todo.id),
	load,
	landed: async () => doneWith((saved) => saved.landed === true),
	unreviewed: async () => doneWith((saved) => saved.unreviewed === true),
	asking: async () => {
		const mine = (await $.todos.list()).filter((todo) => todo.owner?.id === "you" && !todo.done);
		const kept = await Promise.all(mine.map(async (todo) => ({ id: todo.id, saved: await load(todo.id) })));

		return kept.filter(({ saved }) => saved?.ask !== undefined && saved.stopped !== true).map(({ id }) => id);
	},
	stopped: async () => {
		const mine = (await $.todos.list()).filter((todo) => todo.owner?.id === "you" && !todo.done);
		const kept = await Promise.all(mine.map(async (todo) => ({ id: todo.id, saved: await load(todo.id) })));

		return kept.filter(({ saved }) => saved?.stopped === true).map(({ id }) => id);
	},
	tally: {
		read: async () => {
			const kept = await $.store.get({ key: TALLY });

			return kept !== null && kept !== true && "tally" in kept && kept.tally !== undefined ? kept.tally : {};
		},
		write: async (tally) => void (await $.store.set({ key: TALLY, value: { tally } })),
	},
	past: async () => {
		const kept = await $.store.get({ key: FOUND });

		return kept !== null && kept !== true && "found" in kept ? kept.found : undefined;
	},
	prLink: async (number) => {
		let found: RegExpExecArray | null = null;

		try {
			found = /github\.com[:/](.+?)(?:\.git)?$/.exec(git(["remote", "get-url", "origin"], await project()).trim());
		} catch {
			return undefined;
		}


		return found === null ? undefined : `https://github.com/${found[1]}/pull/${number}`;
	},
	learn: learn === undefined ? undefined : async (id, run, name) => learn.ended(id, run, name, (await $.todos.get({ id })).title),
	remove: async (id) => void (await $.todos.delete({ operation: `hum-delete-${id}`, ids: [id] })),
	save: async (id, record) => {
		await $.store.set({ key: runKey(id), value: record ?? null });
	},
	pad: async (ref) => (await $.pads.read({ name: ref })).text,
	comments: async (id) => (await $.todos.comments({ id })).map((comment) => ({ author: comment.author.id, body: comment.body })),
	settings: () => $.settings.get(),
	checkCommand: async () => (await $.project.get()).worktrees.check ?? undefined,
	runCheck: async ({ command, branch, onBase, at }) => {
		const folder = await project();

		return at === undefined ? runCheck(command, onBase ? folder : worktreeOf(folder, branch)) : runAt(command, worktreeOf(folder, branch), at);
	},
	repro: async (branch) => {
		const cwd = worktreeOf(await project(), branch);
		const git = (...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
		const base = git("merge-base", "HEAD", baseBranch(await project()));
		const paths = git("diff", "--name-only", base, "HEAD").split("\n").filter((path) => path !== "");

		return { commit: git("rev-parse", "HEAD"), files: contentIds(cwd, paths) };
	},
	changes: async (branch) => readChange(worktreeOf(await project(), branch), shipped, baseBranch(await project())),
	blobs: async (branch, paths) => contentIds(worktreeOf(await project(), branch), paths),
	commit: async (branch, message) => commitAll(worktreeOf(await project(), branch), message),
	spawn: async (params) => $.agents.spawn({ cwd: await project(), ...params }),
	show: async (panel) => {
		try {
			await on.show(await over(panel));
		} catch (error) {
			console.error("hum could not draw its panel", error);
		}
	},
	ask: async (params) => {
		await $.todos.ask(params);
		await mirror?.asked(params.id, params.text, params.choices);
	},
	comment: async (id, body) => {
		await $.todos.comment({ id, body });
	},
	complete: async (id) => {
		await $.todos.complete({ id });
	},
	handToUser: async (id) => {
		await $.todos.assign({ id, owner: { kind: "user", id: "you", parent: null } });
	},
	takeBack: async (id) => {
		await $.todos.assign({ id, owner: { kind: "ext", id: SELF, parent: null } });
	},
	parts: {
		create: async (part) => (await $.todos.create({ title: part.title, body: part.body, blockers: [...part.blockers] })).id,
		own: async (id) => {
			await $.todos.assign({ id, owner: { kind: "ext", id: SELF, parent: null } });
		},
		block: async (id, blockers) => {
			await $.todos.setBlockers({ id, blockers: [...blockers] });
		},
		list: async () => new Map((await $.todos.list()).map((todo) => [todo.id, { done: todo.done, mine: todo.owner?.id === SELF }])),
	},
	openPr: async (change) => {
		const folder = await project();
		const files = git(["diff", "--name-only", `${change.base}...${change.branch}`], folder).split("\n").filter((path) => path !== "");
		const closes = change.todo === undefined ? undefined : await mirror?.closes(change.todo);

		return $.github.prCreate({ head: change.branch, base: change.base, title: change.title, body: closes === undefined ? change.body : `${change.body}\n\n${closes}`, labels: labelsFor(files, shipped.growthLabels) });
	},
	armAutoMerge: async (number) => {
		await $.github.prAutoMerge({ number });
	},
	disarmAutoMerge: async (number) => void (await ghIn(await project())(["pr", "merge", String(number), "--disable-auto"])),
	draftPr: async (number) => void (await ghIn(await project())(["pr", "ready", String(number), "--undo"])),
	readyPr: async (number) => void (await ghIn(await project())(["pr", "ready", String(number)])),
	closePr: async (number) => void (await ghIn(await project())(["pr", "close", String(number)])),
	land: async (agent) => {
		try {
			await $.agents.land({ id: agent });

			return { merged: true };
		} catch (error) {
			return { refused: error instanceof Error ? error.message : "landing failed" };
		}
	},
	base: async () => baseBranch(await project()),
	requiresPr: async (base) => (await $.github.branchRules({ branch: base })).requiresPr,
	choose: (params) => $.models?.choose(params) ?? Promise.reject(new Error("models are not declared")),
	needsApproval: async (base) => {
		const rules = z.array(z.object({ type: z.string(), parameters: z.object({ required_approving_review_count: z.number().optional() }).optional() })).parse(JSON.parse(await ghIn(await project())(["api", "repos/{owner}/{repo}/rules/branches/" + base])));

		return rules.some((rule) => rule.type === "pull_request" && (rule.parameters?.required_approving_review_count ?? 0) > 0);
	},
	prState: async (number) => {
		const seen = z.object({ state: z.string() }).parse(JSON.parse(await ghIn(await project())(["pr", "view", String(number), "--json", "state"])));

		return seen.state === "MERGED" ? "merged" : seen.state === "CLOSED" ? "closed" : "open";
	},
	requiredChecks: async (base) => (await $.github.branchRules({ branch: base })).requiredChecks ?? [],
	draftPath: async (branch) => {
		const cwd = worktreeOf(await project(), branch);
		const rel = git(["rev-parse", "--git-path", "hum"], cwd);

		if (rel === "") return undefined;

		const dir = isAbsolute(rel) ? rel : join(cwd, rel);

		mkdirSync(dir, { recursive: true });

		return join(dir, "draft.html");
	},
	draftExists: async (path) => existsSync(path),
	syncBase: async (base) => syncBase(await project(), base),
	pushBase: async (base) => pushBase(await project(), base),
	unlanded: async (branch) => {
		return unlandedFiles(worktreeOf(await project(), branch));
	},
	publish: async (branch, as) => {
		const folder = await project();

		git(["branch", "-f", as, branch], folder);
		git(["push", "origin", `${as}:refs/heads/${as}`], folder);
	},
	push: async (branch) => {
		git(["push", "origin", `${branch}:refs/heads/${branch}`], worktreeOf(await project(), branch));
	},
	head: async (branch) => git(["rev-parse", branch], await project()) || undefined,
	bring: async (branch, base) => bringBase(worktreeOf(await project(), branch), base),
	issues: async (numbers) => askIssues(ghIn(await project()), numbers),
	issueFiled: async (todo) => {
		const listed = z.array(z.object({ number: z.number() })).parse(JSON.parse(await ghIn(await project())(["issue", "list", "--state", "all", "--search", `"${filedMark(todo)}" in:body`, "--json", "number", "--limit", "1"])));

		return listed[0]?.number;
	},
	linkPr: async (id, number, closes = true) => {
		if (closes) await $.todos.update({ id, title: null, body: null, pr: number });
		else await $.todos.update({ id, title: null, body: null, pr: number, pr_closes: false });
	},
	patchId: async (branch) => {
		const folder = await project();
		const diff = execFileSync("git", ["diff", `${baseBranch(folder)}...${branch}`], { cwd: folder, encoding: "utf8" });

		return execFileSync("git", ["patch-id", "--stable"], { input: diff, encoding: "utf8" }).split(" ")[0] || undefined;
	},
	send: async (agent, body) => {
		await $.messages.send({ to: agent, kind: "note", body });
	},
	startCi: async (params) => {
		try {
			await $.ci.start(params);

			return { refused: false };
		} catch (error) {
			if (error instanceof Error && error.message.startsWith("public_repo")) return { refused: true };

			throw error;
		}
	},
	agents: async () => (await $.rail.tree()).filter((node) => node.kind === "agent").map((node) => node.id),
	started: async (group, name) => (await $.rail.tree()).findLast((node) => node.kind === "agent" && node.name === name && node.parent?.endsWith(`/group/${group}`) === true)?.id,
	stop: async (agent) => void (await $.agents.stop?.({ id: agent })),
	worktree: async (branch) => makeWorktree(await project(), branch),
	hideAll: async (group) => {
		for (const node of (await $.rail.tree()).filter((own) => own.kind === "agent" && own.parent?.endsWith(`/group/${group}`) === true)) await $.agents.setVisibility?.({ id: node.id, visibility: "internal" });
	},
	gone: async (ids) => {
		const listed = new Map((await $.todos.list()).map((todo) => [todo.id, todo.done]));

		return ids.filter((id) => listed.get(id) !== false);
	},
	ended: async (agent) => {
		const node = (await $.rail.tree()).find((own) => own.kind === "agent" && own.id === agent);

		return node?.status?.kind === "done" ? (node.ended_by ?? "ended") : undefined;
	},
	has: async (agent) => (await $.rail.tree()).some((node) => node.kind === "agent" && node.id === agent),
	};
};

export function register(on: On, hello: Hello | null, $: Dollar): void {
	const history = hello === null || hello.granted.includes("history") ? $.history : undefined;

	let intake: ReturnType<typeof createIntake> | undefined;

	const mirror = {
		asked: async (id: number, text: string, choices: readonly string[]) => void (await intake?.asked(id, text, choices)),
		closes: async (id: number) => intake?.closes(id),
	};

	let current: Promise<Awaited<ReturnType<typeof createRuns>>> | undefined;

	const types = createTypes($.store);

	const learn = createLearn({
		load: async () => {
			const kept = await $.store.get({ key: LOOKED });

			return kept !== null && kept !== true && "looked" in kept ? kept.looked : { cases: {}, out: {}, ended: 0 };
		},
		save: async (looked) => void (await $.store.set({ key: LOOKED, value: { looked } })),
		types: async () => Promise.all((await types.all()).map(async (type) => ({ type, version: (await types.newest(type.name))?.version ?? 0 }))),
		marks: async (todo) => (await history?.read({ limit: 1, todo }))?.asks[0],
		outside: async (since) => {
			const asks: HistoryAsk[] = [];
			let before: number | undefined;

			for (;;) {
				const page = await history?.read({ limit: 200, since, before });

				if (page === undefined || page.asks.length === 0) return asks;

				asks.push(...page.asks);
				before = page.asks[page.asks.length - 1]?.start;
			}
		},
		github: async (prs, issues) => readGithub(ghIn((await $.daemon.ping()).project), shipped.reviewCheck, prs, issues),
		add: async (type) => {
			await types.save(type);
			reload();
		},
		undo: async (name) => {
			const done = await types.undo(name);

			reload();

			return done;
		},
		inFlight: async (name) => {
			const mine = (await $.todos.list()).filter((todo) => todo.owner?.id === SELF && !todo.done);
			const kept = await Promise.all(mine.map(async (todo) => ({ id: todo.id, saved: await $.store.get({ key: runKey(todo.id) }) })));
			const own = kept.filter(({ saved }) => saved !== null && saved !== true && "run" in saved && saved.run?.kind === name);

			return Promise.all(own.map(async ({ id }) => (await $.todos.get({ id })).title));
		},
		tooLittle: async () => {
			const kept = await $.store.get({ key: FOUND });

			return kept !== null && kept !== true && "found" in kept && kept.found.tooLittle;
		},
		now: Date.now,
	});

	const page = createPage({
		allowed: history !== undefined,
		sorter: async () => ((await history?.read({ limit: 1 }))?.engines.some((one) => one.engine === "agy" && one.sessions > 0) === true ? "agy" : undefined),
		read: (watch) => audit({ ...auditReads($, history), ...watch }),
		keep: async (found) => void (await $.store.set({ key: FOUND, value: { found } }), await learn.stamp()),
		learn,
		kept: async () => {
			const kept = await $.store.get({ key: FOUND });

			return kept !== null && kept !== true && "found" in kept ? kept.found : undefined;
		},
		save: async (type, examples) => {
			await types.save(type, examples);
			reload();
		},
		types: () => types.all(),
		offers: async () => (await $.models?.list?.())?.engines ?? [],
		inFlight: async (name) => {
			const mine = (await $.todos.list()).filter((todo) => todo.owner?.id === SELF && !todo.done);
			const kept = await Promise.all(mine.map(async (todo) => ({ id: todo.id, saved: await $.store.get({ key: runKey(todo.id) }) })));
			const own = kept.filter(({ saved }) => saved !== null && saved !== true && "run" in saved && saved.run?.kind === name);

			return Promise.all(own.map(async ({ id }) => (await $.todos.get({ id })).title));
		},
		own: async () => {
			const dir = join((await $.daemon.ping()).project, ".hum", "kinds");

			return existsSync(dir) ? readdirSync(dir).filter((file) => file.endsWith(".json")).map((file) => basename(file, ".json")) : [];
		},
		undo: async (name) => {
			const done = await types.undo(name);

			reload();

			return done;
		},
		hadTodo: async () => (await $.store.get({ key: HAD_TODO })) === true || (await $.todos.list()).some((todo) => todo.owner?.id === SELF),
		runsOn: async () => (await $.settings.get()).runsOn,
		show: async (panel) => {
			try {
				await on.show(panel);
			} catch (error) {
				console.error("hum could not draw its panel", error);
			}
		},
	});

	const had = async (): Promise<void> => {
		await $.store.set({ key: HAD_TODO, value: true });
		page.given();
	};

	const boot = async () => {
		const project = (await $.daemon.ping()).project;
		const watch = watchLibrary(project, await types.learned());

		const live = { ...watch.read() };

		reload = () => void Object.assign(live, watch.read());

		intake = createIntake({
			gh: ghIn(project),
			enabled: async () => (await $.settings.get()).githubIntake === true,
			get readyLabel() {
				return (live.config ?? HumConfig.parse(shipped)).readyLabel;
			},
			get ownerLogins() {
				return (live.config ?? HumConfig.parse(shipped)).ownerLogins;
			},
			load: async () => {
				const kept = await $.store.get({ key: INTAKE });

				return kept !== null && kept !== true && "links" in kept ? kept : undefined;
			},
			save: async (kept) => void (await $.store.set({ key: INTAKE, value: kept })),
			file: async ({ title, body }) => {
				const { id } = await $.todos.create({ title, body, blockers: [] });

				await $.todos.assign({ id, owner: { kind: "ext", id: SELF, parent: null } });

				return id;
			},
			answer: async (id, text) => void (await $.todos.answer({ id, text })),
			earlier: async () => {
				const owned = (await $.todos.list()).filter((todo) => todo.owner?.id === SELF);

				return Promise.all(owned.map(async ({ id }) => ({ id, body: (await $.todos.get({ id })).body })));
			},
		});

		const runs = createRuns(hostOf(on, $, mirror, page.over, learn), live);

		await runs.restore().catch((error: Error) => console.error("hum restore:", error));

		return runs;
	};

	let reload = (): void => undefined;

	const restored = (): Promise<Awaited<ReturnType<typeof createRuns>>> =>
		(current ??= boot().catch((error: Error) => {
			current = undefined;
			throw error;
		}));

	restored().then(page.draw).catch((error: Error) => console.error("hum start:", error));

	const setup = createSetup({
		recorded: async () => (await $.store.get({ key: RECORD })) != null,
		record: async () => void (await $.store.set({ key: RECORD, value: true })),
		spawn: async ({ prompt, name }) => $.agents.spawn({ cwd: (await $.daemon.ping()).project, prompt, name, model: "sonnet", visibility: "shown" }),
	});

	on("action", { name: "hum.setup", label: "Set hum up" }, async () => {
		await setup.again();
	});

	for (const [command, name] of [["hum.runs-on", "runsOn"], ["hum.default-kind", "defaultKind"]] as const) {
		on("action", { name: command, label: "Save a hum setting" }, async (_dollar, { args }) => {
			await $.settings.set({ name, value: SettingArgs.parse(args).value });
		});
	}

	if (process.env.GITHUB_RUN_ID === undefined) setup.first().catch((error: Error) => console.error("hum setup:", error));

	on<CiStepArgs>("action", { name: "ci.step", label: "Step" }, async (_dollar, { args }) => {
		await (await restored()).step({ todo: args.todo.id, step: args.step, branch: args.branch, answer: args.answer });
	});

	on<unknown>("action", { name: "ci.land", label: "Land" }, async (_dollar, { args }) => {
		await landOnRunner(LandArgs.parse(args));
	});

	on<StepEndedArgs>("action", { name: "hum.step-ended", label: "Report how a step went" }, async (_dollar, { args }) => {
		return (await restored()).reported(args);
	});

	if (process.env.GITHUB_RUN_ID === undefined) {
		pollEvery(POLL_MS, async () => {
			await restored();
			reload();
			await (await restored()).sweep();
			await (await restored()).late();
			await intake?.poll();
			await intake?.read();
		});
	}

	on("todo", async (_dollar, frame) => {
		if (frame.event === "owned") {
			await had();
			await (await restored()).owned(frame.id);
		}
		else if (frame.event === "unblocked") await (await restored()).unblocked(frame.id);
		else if (frame.event === "ready" && frame.ready !== undefined) await (await restored()).ready(frame.ready);
		else if (frame.event === "answered" && frame.answer != null) {
			await (await restored()).answered(frame.id, { text: frame.answer });
			await intake?.answered(frame.id, frame.answer);
		}
		else if (frame.event === "pr" && frame.pr != null) await (await restored()).pr(frame.id, frame.pr);
		else if (frame.event === "taken" || frame.event === "lapsed") await (await restored()).dropped(frame.id);
	});

	const give = async (title: string): Promise<void> => {
		const name = title.trim();

		if (name === "") return;

		const { id } = await $.todos.create({ title: name, body: "", blockers: [] });

		await $.todos.assign({ id, owner: { kind: "ext", id: SELF, parent: null } });
		await had();
	};

	on("click", async (_dollar, frame) => {
		if (await page.click(frame)) return;

		if (frame.action === "hum.add") await give(frame.inputs?.title ?? "");
		else if (frame.action === "hum.stop" && frame.args.todo !== undefined) await (await restored()).halted(frame.args.todo);
		else if (frame.action === "hum.give-back" && frame.args.todo !== undefined) await (await restored()).returned(frame.args.todo);
		else if (frame.action === "hum.skip" && frame.args.todo !== undefined && frame.args.step !== undefined) await (await restored()).skipAsk(frame.args.todo, frame.args.step);
		else if (frame.action === "hum.skip-do" && frame.args.todo !== undefined && frame.args.step !== undefined) await (await restored()).skipDo(frame.args.todo, frame.args.step, frame.inputs?.why ?? "");
		else if (frame.action === "hum.skip-cancel" && frame.args.todo !== undefined) await (await restored()).skipCancel(frame.args.todo);
		else if (frame.action === "hum.put-back" && frame.args.todo !== undefined && frame.args.step !== undefined) await (await restored()).putBack(frame.args.todo, frame.args.step);
		else if (frame.action === "hum.pick-type" && frame.args.todo !== undefined) await (await restored()).answered(frame.args.todo, { choice: frame.args.type ?? frame.inputs?.[`pick-${frame.args.todo}`] ?? "" });
		else if (frame.action === "hum.delete-ask" && frame.args.todo !== undefined) await (await restored()).deleteAsk(frame.args.todo);
		else if (frame.action === "hum.delete-cancel" && frame.args.todo !== undefined) await (await restored()).deleteCancel(frame.args.todo);
		else if (frame.action === "hum.delete-do" && frame.args.todo !== undefined) await (await restored()).deleteDo(frame.args.todo);
		else if (frame.action === "hum.older" && frame.args.group !== undefined) await (await restored()).older(frame.args.group);
		else if (frame.action === "hum.newest" && frame.args.group !== undefined) await (await restored()).newest(frame.args.group);
		else if (frame.action === "hum.clear" && frame.args.todo !== undefined) await (await restored()).cleared(frame.args.todo);
	});

	on("ask", async (_dollar, frame) => {
		if (frame.item == null) await give(frame.text.replace(/^\s*@hum\b\s*/i, ""));
	});

	on("agent", async (_dollar, frame) => {
		if (frame.event === "ended") await (await restored()).ended(frame.agent, frame.result);
		else if (frame.event === "idle") await (await restored()).idle(frame.agent);
		else if (frame.event === "stalled" && frame.cause != null) await (await restored()).stalled(frame.agent, frame.cause, frame.waitingOn);
	});
}
