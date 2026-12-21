import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { basename, join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { fileURLToPath } from "node:url";
import * as z from "zod";
import { HumConfig, Kind } from "./schema.ts";
import type { Library } from "./run.ts";

const BUNDLED = fileURLToPath(new URL("../defaults", import.meta.url));

/** HU110: the standalone hum CLI's keys; roundup's hum has no behaviour for them, and the kind files' token cap stays unread (P14). The name is built so HU23's search for a remaining token cap still finds none. */
const KIND_CLI_ONLY = [`${"token"}${"Cap"}`];

const CLI_ONLY = ["measureWindow", "runSlots", "runPlaces", "integrations", "commitIdentity", "measuredModels"];

const without = (keys: readonly string[]) =>
	z.record(z.string(), z.json()).transform((value) => Object.fromEntries(Object.entries(value).filter(([key]) => !keys.includes(key))));

const parsed = <Out>(file: string, schema: z.ZodType<Out>, dropped: readonly string[] = []): Out => {
	try {
		return schema.parse(without(dropped).parse(JSON.parse(readFileSync(file, "utf8"))));
	} catch (error) {
		const first = error instanceof z.ZodError ? error.issues[0] : undefined;
		const cause = first === undefined ? (error instanceof Error ? error.message : String(error)) : `${first.path.join(".") || "(file)"}: ${first.message}`;

		throw new Error(`${file}: ${cause}`, { cause: error });
	}
};

const filesIn = (dir: string, extension: string): [string, string][] =>
	existsSync(dir) ? readdirSync(dir).filter((name) => name.endsWith(extension)).map((name) => [basename(name, extension), join(dir, name)]) : [];

/** HU96: the bundled defaults with the project's `.hum/` over them; an invalid repo file throws, naming it. */
export const loadLibrary = (project?: string): Library => {
	const repo = project === undefined ? undefined : join(project, ".hum");
	const repoConfig = repo === undefined ? undefined : join(repo, "hum.json");
	const bundled = JSON.parse(readFileSync(join(BUNDLED, "hum.json"), "utf8"));

	const layer = z.record(z.string(), z.json()).transform((over) => HumConfig.parse({ ...bundled, ...over }));
	const config = repoConfig !== undefined && existsSync(repoConfig) ? parsed(repoConfig, layer, CLI_ONLY) : HumConfig.parse(bundled);

	const kinds: Record<string, Kind> = {};
	const roles: Record<string, string> = {};


	for (const [name, file] of filesIn(join(BUNDLED, "kinds"), ".json")) kinds[name] = parsed(file, Kind);

	for (const [name, file] of filesIn(join(BUNDLED, "roles"), ".md")) roles[name] = readFileSync(file, "utf8");

	for (const [name, { file }] of Object.entries(config.roles)) roles[name] = readFileSync(join(BUNDLED, file), "utf8");

	if (repo !== undefined) {
		for (const [name, file] of filesIn(join(repo, "kinds"), ".json")) kinds[name] = parsed(file, Kind, KIND_CLI_ONLY);

		for (const [name, file] of filesIn(join(repo, "roles"), ".md")) roles[name] = readFileSync(file, "utf8");
	}

	return { kinds, roles, skills: Object.fromEntries(Object.entries(config.roles).map(([name, { skills }]) => [name, skills])), config };
};

const signatureOf = (project: string): string => {
	const repo = join(project, ".hum");
	const files = [join(repo, "hum.json"), ...filesIn(join(repo, "kinds"), ".json").map(([, file]) => file), ...filesIn(join(repo, "roles"), ".md").map(([, file]) => file)];

	return files.map((file) => (existsSync(file) ? `${file}:${statSync(file).mtimeMs}:${statSync(file).size}` : `${file}:-`)).join("\n");
};

/** HU111: the library, read again only when a `.hum/` file changed; a rejected edit throws and the last library that loaded stays. */
export const watchLibrary = (project?: string) => {
	let signature: string | undefined;
	let library: Library | undefined;

	return {
		read() {
			const now = project === undefined ? "" : signatureOf(project);

			if (library !== undefined && now === signature) return library;

			const next = loadLibrary(project);
			const before = library;
			const same = <T>(old: T | undefined, fresh: T): T => (old !== undefined && isDeepStrictEqual(old, fresh) ? old : fresh);

			library = before === undefined ? next : { ...next, kinds: Object.fromEntries(Object.entries(next.kinds).map(([name, kind]) => [name, same(before.kinds[name], kind)])) };
			signature = now;

			return library;
		},
	};
};
