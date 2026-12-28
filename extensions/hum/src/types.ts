import { isDeepStrictEqual } from "node:util";
import * as z from "zod";
import type { Library, Saved } from "./saved.ts";
import { kindOf, Type } from "./type.ts";
import type { Kind } from "./schema.ts";

const TYPES = "types";

const EXAMPLES = "type-examples";

const Kept = z.record(z.string(), z.strictObject({ newest: z.int().positive(), undo: z.int().positive().optional(), versions: z.record(z.string(), Type) }));

type Kept = z.infer<typeof Kept>;

const Examples = z.record(z.string(), z.array(z.strictObject({ title: z.string(), pr: z.int().positive().optional() })));

type Examples = z.infer<typeof Examples>;

export type Example = Examples[string][number];

export type Version = { readonly name: string; readonly version: number };

export type Accepted = { readonly types: Kept } | { readonly examples: Examples };

export type Store = {
	readonly get: (args: { key: string }) => Promise<object | true | null>;
	readonly set: (args: { key: string; value: Accepted }) => Promise<object>;
};

export type Learned = {
	readonly signature: () => string;
	readonly kinds: () => { readonly named: Readonly<Record<string, Kind>>; readonly versions: Readonly<Record<string, Kind>> };
};

const versionKey = (name: string, version: number): string => `${name}@${version}`;

export const savedKind = (library: Library, run: Pick<NonNullable<Saved["run"]>, "kind" | "version">): Kind | undefined =>
	run.version === undefined ? library.kinds[run.kind] : library.versions?.[versionKey(run.kind, run.version)];

const content = (step: Type["steps"][number]) => ({ ...step, same: undefined });

const learnedOf = (kept: Kept): Learned => ({
	signature: () => Object.entries(kept).map(([name, { newest, versions }]) => `${name}:${newest}:${Object.keys(versions).join(",")}`).join("\n"),
	kinds: () => {
		const named: Record<string, Kind> = {};
		const versions: Record<string, Kind> = {};

		for (const [name, entry] of Object.entries(kept)) {
			for (const [version, type] of Object.entries(entry.versions)) versions[versionKey(name, Number(version))] = kindOf(type);

			const latest = versions[versionKey(name, entry.newest)];

			if (latest !== undefined) named[name] = latest;
		}

		return { named, versions };
	},
});

export const createTypes = (store: Store) => {
	let kept: Kept = {};
	let examples: Examples = {};
	let loaded = false;

	const load = async () => {
		if (loaded) return;

		const [types, shown] = await Promise.all([store.get({ key: TYPES }), store.get({ key: EXAMPLES })]);

		kept = z.object({ types: Kept }).safeParse(types).data?.types ?? {};
		examples = z.object({ examples: Examples }).safeParse(shown).data?.examples ?? {};
		loaded = true;
	};

	const persist = async () => {
		await store.set({ key: TYPES, value: { types: kept } });
		await store.set({ key: EXAMPLES, value: { examples } });
	};

	const newest = (name: string): Type | undefined => {
		const entry = kept[name];

		return entry === undefined ? undefined : entry.versions[String(entry.newest)];
	};

	const write = (type: Type): number => {
		const entry = kept[type.name];
		const version = Math.max(0, ...Object.keys(entry?.versions ?? {}).map(Number)) + 1;

		const versions = { ...entry?.versions, [String(version)]: structuredClone(type) };

		kept[type.name] = entry === undefined ? { newest: version, versions } : { newest: version, undo: entry.newest, versions };

		return version;
	};

	const own = (type: Type): Type => ({
		...type,
		steps: type.steps.map((step) => {
			if (step.same === undefined) return step;

			const from = newest(step.same.type)?.steps.find(({ id }) => id === step.same?.step);
			const { same, ...rest } = step;

			return from !== undefined && isDeepStrictEqual(content(from), content({ ...rest, id: from.id })) ? step : rest;
		}),
	});

	const follow = (changed: string) => {
		const source = newest(changed);

		for (const name of Object.keys(kept)) {
			const type = name === changed ? undefined : newest(name);

			if (type === undefined) continue;

			const steps = type.steps.map((step) => {
				if (step.same?.type !== changed) return step;

				const from = source?.steps.find(({ id }) => id === step.same?.step);

				if (from === undefined) {
					const { same, ...rest } = step;

					return rest;
				}

				return { ...from, id: step.id, same: step.same };
			});

			if (!isDeepStrictEqual(steps, type.steps)) write({ ...type, steps });
		}
	};

	return {
		async save(type: Type, example?: Example | readonly Example[]): Promise<number> {
			await load();

			const version = write(own(Type.parse(type)));

			follow(type.name);

			const added = example === undefined ? [] : [example].flat();

			if (added.length > 0) examples[type.name] = [...(examples[type.name] ?? []), ...added];

			await persist();

			return version;
		},
		async undo(name: string): Promise<boolean> {
			await load();

			const entry = kept[name];

			if (entry?.undo === undefined) return false;

			kept[name] = { newest: entry.undo, versions: entry.versions };
			await persist();

			return true;
		},
		async newest(name: string): Promise<{ type: Type; version: number } | undefined> {
			await load();

			const type = newest(name);

			return type === undefined ? undefined : { type, version: kept[name]?.newest ?? 0 };
		},
		async all(): Promise<Type[]> {
			await load();

			return Object.keys(kept).flatMap((name) => newest(name) ?? []);
		},
		async examples(name: string): Promise<Example[]> {
			await load();

			return examples[name] ?? [];
		},
		async drop(inUse: readonly Version[]): Promise<void> {
			await load();

			for (const [name, entry] of Object.entries(kept)) {
				const keep = new Set([entry.newest, entry.undo]);

				for (const use of inUse) if (use.name === name) keep.add(use.version);

				entry.versions = Object.fromEntries(Object.entries(entry.versions).filter(([version]) => keep.has(Number(version))));
			}

			await persist();
		},
		async learned(): Promise<Learned> {
			await load();

			return learnedOf(kept);
		},
	};
};
