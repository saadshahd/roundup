import { readFileSync } from "node:fs";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import { createRuns, type Host, type Library } from "../src/run.ts";
import type { PrFrame } from "../src/landing.ts";
import type { Saved, Tally } from "../src/saved.ts";
import { HumConfig as Config, Kind } from "../src/schema.ts";
import { kindOf } from "../src/type.ts";
import { change } from "./type-fixtures.ts";

const feature = Kind.parse(JSON.parse(readFileSync(new URL("../defaults/kinds/feature.json", import.meta.url), "utf8")));

const loop = Kind.parse({ ...feature, machine: { id: "loop", version: "1", initial: "reviewing", states: {
	reviewing: { invoke: { src: "review", onError: { target: "stuck" } }, on: { approve: { target: "merging" } } },
	fixing: { invoke: { src: "fix", onDone: { target: "reviewing" }, onError: { target: "stuck" } } },
	merging: { on: { merged: { target: "done" } } },
	stuck: { tags: ["stuck"] },
	done: { type: "final" },
} } });

const plain = Kind.parse({ ...feature, machine: { id: "loop", version: "1", initial: "building", states: {
	building: { invoke: { src: "build", onDone: { target: "merging" }, onError: { target: "stuck" } } },
	merging: { on: { merged: { target: "done" } } },
	stuck: { tags: ["stuck"] },
	done: { type: "final" },
} } });

const chore = Kind.parse({ ...feature, machine: { id: "chore", version: "1", initial: "building", states: {
	building: { invoke: { src: "build", onDone: { target: "done" }, onError: { target: "stuck" } } },
	stuck: { tags: ["stuck"] },
	done: { type: "final" },
} } });

const typed = kindOf({ ...change, steps: change.steps.filter((one) => one.id === "ask" || one.id === "build" || one.id === "merge") });

type Kept = { tally: Tally };

export type Setup = { kind?: "typed" | "chore" | "loop" | "plain"; requiresPr?: boolean; todosAtOnce?: number; labels?: string[]; patches?: string[]; reviewCheck?: string; refusePush?: boolean; saved?: Record<number, Saved>; owned?: number[]; tally?: Tally | undefined; body?: string | undefined; title?: string; host?: Partial<Host>; kinds?: Record<string, Kind>; versions?: Record<string, Kind> };

export const frame = (over: Partial<PrFrame> = {}): PrFrame => ({ number: 7, head: "h1", state: "waiting", approved: false, passed: [], failed: [], changes: [], ...over });

export const failed = (head = "h1"): PrFrame => frame({ head, state: "failed", failed: [{ name: "build", link: "https://ci/build" }] });

export const textsOf = (panel: Panel | undefined): string[] => Object.values(panel?.elements ?? {}).flatMap((element) => (element.kind === "text" ? [element.text] : element.kind === "sentence" ? [element.parts.map((part) => part.text).join("")] : []));

export const setup = (over: Setup = {}) => {
	const calls: string[] = [];
	const asks: { text: string; choices: readonly string[] }[] = [];
	const comments: string[] = [];
	const spawns: string[] = [];
	const panels: Panel[] = [];
	const patches = [...(over.patches ?? ["p"])];
	const store = new Map<number, Saved>(Object.entries(over.saved ?? {}).map(([id, saved]) => [Number(id), saved]));
	const kept: Kept = { tally: over.tally ?? {} };
	const state = { head: "h1", conflicts: new Array<string>(), refusePush: over.refusePush ?? false };

	const host: Host = {
		todo: async (id) => ({ id, title: over.title ?? `Todo ${id}`, body: over.body ?? `Kind: ${over.kind ?? "loop"}`, refs: [] }),
		pad: async () => "",
		comments: async () => [],
		settings: async () => ({ todosAtOnce: over.todosAtOnce ?? 1, runCap: 99 }),
		spawn: async (params) => {
			spawns.push(params.prompt);

			return { id: `agent-${spawns.length}` };
		},
		ask: async (params) => void asks.push(params),
		send: async () => undefined,
		has: async () => false,
		complete: async (id) => void calls.push(`complete ${id}`),
		handToUser: async () => undefined,
		takeBack: async (id) => void calls.push(`take-back ${id}`),
		comment: async (_id, body) => void comments.push(body),
		stop: async () => undefined,
		openPr: async (change) => {
			calls.push(`open ${change.branch}->${change.base}`);

			return { number: 7, missingLabels: over.labels };
		},
		armAutoMerge: async (number) => void calls.push(`arm ${number}`),
		land: async () => ({ merged: true }),
		base: async () => "main",
		requiresPr: async () => over.requiresPr ?? true,
		push: async (branch) => {
			calls.push(`push ${branch}`);

			if (state.refusePush) throw new Error("the remote refused the push");
		},
		head: async () => state.head,
		bring: async (_branch, base) => {
			calls.push(`bring ${base}`);

			return { conflicts: state.conflicts };
		},
		tally: { read: async () => kept.tally, write: async (next) => void (kept.tally = next) },
		prLink: async (number) => `https://github.com/o/r/pull/${number}`,
		linkPr: async (id, number, closes) => void calls.push(`link ${id} #${number}${closes === false ? " no-close" : ""}`),
		patchId: async () => (patches.length > 1 ? patches.shift() : patches[0]),
		show: async (panel) => void panels.push(panel),
		owned: async () => over.owned ?? [],
		load: async (id) => store.get(id),
		save: async (id, record) => void (record === undefined ? store.delete(id) : store.set(id, record)),
	};

	const base: Library = { kinds: over.kind === "chore" ? { loop, plain, chore } : over.kind === "typed" ? { loop, plain, typed } : { loop, plain }, roles: { review: "REVIEW", fix: "FIX", build: "BUILD" } };
	const config = over.reviewCheck === undefined ? undefined : Config.parse({ ...JSON.parse(readFileSync(new URL("../defaults/hum.json", import.meta.url), "utf8")), reviewCheck: over.reviewCheck });
	const library: Library = config === undefined ? base : { ...base, config };

	const runs = createRuns({ ...host, ...over.host }, { ...library, kinds: { ...library.kinds, ...over.kinds }, versions: over.versions });

	return {
		runs, kept, calls, asks, comments, spawns, panels, state, store,
		panel: () => panels.at(-1),
		follow: async (id = 1) => {
			await runs.owned(id);
			await runs.reported({ agent: `agent-${spawns.length}`, event: "approve" });
		},
		fix: async () => {
			state.head = `h${spawns.length + 1}`;
			await runs.reported({ agent: `agent-${spawns.length}`, event: "done" });
			await runs.reported({ agent: `agent-${spawns.length}`, event: "approve" });
		},
	};
};
