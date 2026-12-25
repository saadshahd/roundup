import { execFile } from "node:child_process";
import { z } from "zod";
import { type Agent, createBoard } from "./board.ts";
import type { Filter, Shown } from "./model.ts";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createCommands } from "./commands.ts";
import { createPulling, type Said } from "./pull.ts";
import { createJira } from "./rest.ts";

type Kept = Readonly<Record<string, string>> | Filter | null;

type Dollar = {
	readonly settings: { get(): Promise<Settings>; secret(of: { name: "apiToken" }): Promise<string | null> };
	readonly store: { get(p: { key: string }): Promise<Kept>; set(p: { key: string; value: Kept }): Promise<object> };
	readonly rail: { tree(): Promise<readonly { id: string; kind: string; name: string; branch?: string | null; status?: { kind: string } | null }[]> };
	readonly agents: {
		spawn(p: { cwd: string; prompt: string; name: string; worktree?: { branch: string }; visibility: "shown" }): Promise<{ id: string }>;
		worktreeState(p: { id: string }): Promise<{ pr?: { number: number }; ci?: { state: string } }>;
	};
	readonly todos: {
		create(p: { title: string; body: string; blockers: number[] }): Promise<{ id: number }>;
		assign(p: { id: number; owner: { kind: "ext"; id: string; parent: null } }): Promise<object>;
		update(p: { id: number; title: string; body: string }): Promise<object>;
		comments(p: { id: number }): Promise<readonly { question?: { open: boolean } }[]>;
		ask(p: { id: number; text: string; choices: readonly string[] }): Promise<object>;
		comment(p: { id: number; body: string }): Promise<object>;
		complete(p: { id: number }): Promise<object>;
		list(): Promise<readonly { id: number; done: boolean; owner: { id: string } | null }[]>;
	};
	readonly messages: { send(p: { to: string; kind: "note"; body: string }): Promise<object> };
	readonly daemon: { ping(): Promise<{ project: string }> };
};

type Settings = { readonly site: string; readonly email: string; readonly projectKey: string };

type Hello = { readonly granted: readonly string[] };

type TodoFrame = { readonly id: number; readonly event: string; readonly answer?: string | null };

const SELF = "ext:jira";

type Click = { readonly action: string; readonly args: { readonly key?: string; readonly card?: string; readonly column?: string; readonly keys?: readonly string[]; readonly status?: string; readonly agent?: string; readonly filter?: Filter; readonly part?: Shown }; readonly inputs?: unknown };

type On = {
	show(panel: Panel): Promise<void>;
	<Args>(event: "action", spec: { name: string; label: string; args?: readonly { key: string; type: "boolean"; required: boolean }[] }, hook: (dollar: Dollar, request: { args: Args }) => Promise<Said | void>): object;
	(event: "click", hook: (dollar: Dollar, frame: Click) => Promise<void>): object;
	(event: "todo", hook: (dollar: Dollar, frame: TodoFrame) => Promise<void>): object;
};

const Links = z.record(z.string(), z.string());

const Inputs = z.record(z.string(), z.string()).catch({});

const Chosen = z.enum(["mine", "all"]);

export function register(on: On, _hello: Hello | null, $: Dollar): void {
	const jira = createJira(async () => ({ ...(await $.settings.get()), apiToken: (await $.settings.secret({ name: "apiToken" })) ?? "" }), fetch);
	const commands = createCommands(jira);

	const pulling = createPulling({
		jira,
		todos: {
			create: async (title, body) => (await $.todos.create({ title, body, blockers: [] })).id,
			assign: async (id) => void (await $.todos.assign({ id, owner: { kind: "ext", id: SELF, parent: null } })),
			retitle: async (id, title, body) => void (await $.todos.update({ id, title, body })),
			ask: async (id, text, choices) => void (await $.todos.ask({ id, text, choices })),
			finish: async (id, note) => {
				if (note !== null) await $.todos.comment({ id, body: note });

				await $.todos.complete({ id });
			},
			open: async () => (await $.todos.list()).filter((todo) => !todo.done).map((todo) => ({ id: todo.id, held: todo.owner?.id === SELF })),
			asking: async (id) => (await $.todos.comments({ id })).some((comment) => comment.question?.open === true),
		},
		pending: async () => Links.catch({}).parse(await $.store.get({ key: "pulls" })),
		setPending: async (pending) => void (await $.store.set({ key: "pulls", value: pending })),
	});

	const board = createBoard({
		jira,
		show: (panel) => on.show(panel),
		agents: async (): Promise<readonly Agent[]> => (await $.rail.tree()).filter((node) => node.kind === "agent").map((node) => ({ id: node.id, name: node.name, state: node.status?.kind ?? "", branch: node.branch ?? "" })),
		filter: async () => Chosen.nullable().catch(null).parse(await $.store.get({ key: "filter" })),
		setFilter: async (filter) => void (await $.store.set({ key: "filter", value: filter })),
		links: async () => Links.catch({}).parse(await $.store.get({ key: "links" })),
		setLinks: async (links) => void (await $.store.set({ key: "links", value: links })),
		spawn: async ({ name, branch, prompt }) => $.agents.spawn({ cwd: (await $.daemon.ping()).project, prompt, name, worktree: { branch }, visibility: "shown" }),
		pull: async ({ name, prompt }) => $.agents.spawn({ cwd: (await $.daemon.ping()).project, prompt, name, visibility: "shown" }),
		passed: async (agent) => {
			const state = await $.agents.worktreeState({ id: agent }).catch(() => null);

			return state?.pr !== undefined && state.ci?.state === "passed";
		},
		reviewed: async () => Links.catch({}).parse(await $.store.get({ key: "reviewed" })),
		setReviewed: async (reviewed) => void (await $.store.set({ key: "reviewed", value: reviewed })),
		send: async (agent, body) => void (await $.messages.send({ to: agent, kind: "note", body })),
		open: async (url) => void execFile(process.platform === "darwin" ? "open" : "xdg-open", [url], () => undefined),
	});

	on<{ readonly selected: boolean }>("action", { name: "jira.selected", label: "Tell Jira whether its Mode is selected", args: [{ key: "selected", type: "boolean", required: true }] }, async (_dollar, { args }) => {
		await board.select(args.selected);
	});

	on<{ readonly key: string }>("action", { name: "jira.view", label: "Read a Jira ticket" }, async (_dollar, { args }) => commands.view(args.key));
	on<{ readonly key: string; readonly status: string }>("action", { name: "jira.move", label: "Move a Jira ticket" }, async (_dollar, { args }) => commands.move(args.key, args.status));
	on<{ readonly key: string; readonly text: string }>("action", { name: "jira.comment", label: "Comment on a Jira ticket" }, async (_dollar, { args }) => commands.comment(args.key, args.text));
	on<{ readonly keys: string }>("action", { name: "jira.pull", label: "Ask the owner to add Jira tickets to the sprint" }, async (_dollar, { args }) => pulling.ask(args.keys.split(/[\s,]+/).filter((key) => key !== "")));

	on("todo", async (_dollar, frame) => {
		if (frame.event === "answered" && frame.answer != null) await pulling.answered(frame.id, frame.answer);
	});

	on("click", async (_dollar, frame) => {
		if (frame.action === "jira.filter" && frame.args.filter !== undefined) await board.filter(frame.args.filter);
		else if (frame.action === "jira.show" && frame.args.part !== undefined) await board.show(frame.args.part);
		else if (frame.action === "jira.refresh") await board.refresh();
		else if (frame.action === "jira.tick" && frame.args.key !== undefined) await board.tick(frame.args.key);
		else if (frame.action === "jira.move" && frame.args.key !== undefined && frame.args.status !== undefined) await board.move(frame.args.key, frame.args.status);
		else if (frame.action === "jira.drop" && frame.args.card !== undefined && frame.args.column !== undefined) await board.drop(frame.args.card, frame.args.column);
		else if (frame.action === "jira.add" && frame.args.keys !== undefined) await board.add(frame.args.keys);
		else if (frame.action === "jira.start" && frame.args.key !== undefined) await board.start(frame.args.key, Inputs.parse(frame.inputs));
		else if (frame.action === "jira.pull-start") await board.pull(Inputs.parse(frame.inputs));
		else if (frame.action === "jira.send" && frame.args.key !== undefined && frame.args.agent !== undefined) await board.send(frame.args.key, frame.args.agent, Inputs.parse(frame.inputs));
		else if (frame.action === "jira.open" && frame.args.key !== undefined) await board.open(frame.args.key);
	});
}
