import { mkdirSync, mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { loadLibrary, watchLibrary } from "../src/library.ts";
import { kindAndVersion } from "../src/steps.ts";
import { createTypes, savedKind, type Store } from "../src/types.ts";
import { change, draftFirst, findOut } from "./type-fixtures.ts";

const memory = () => {
	const kept = new Map<string, unknown>();
	const store: Store = { get: async ({ key }) => kept.get(key) ?? null, set: async ({ key, value }) => kept.set(key, value) && {} };

	return { kept, store };
};

describe("hu204_types_live_in_the_store_and_write_no_repository_file", () => {
	it("keeps a saved type in the store and leaves the project folder alone", async () => {
		const project = mkdtempSync(join(tmpdir(), "hum-"));
		const { kept, store } = memory();

		await createTypes(store).save(change);

		expect([...kept.keys()].sort()).toEqual(["type-examples", "types"]);
		expect(readdirSync(project)).toEqual([]);
	});
});

describe("hu204_examples_are_stored_apart", () => {
	it("holds a title and a PR number beside the type, not in it", async () => {
		const { kept, store } = memory();
		const types = createTypes(store);

		await types.save(change, { title: "Add the thing", pr: 41 });

		expect(JSON.stringify(kept.get("types"))).not.toContain("Add the thing");
		expect(await types.examples("Change")).toEqual([{ title: "Add the thing", pr: 41 }]);
	});
});

describe("hu204_a_save_makes_a_version", () => {
	it("numbers each save and reads the newest", async () => {
		const types = createTypes(memory().store);

		expect(await types.save(change)).toBe(1);
		expect(await types.save({ ...change, steps: change.steps.map((one) => (one.id === "issue" ? { ...one, prompt: "Write it" } : one)) })).toBe(2);
		expect((await types.newest("Change"))?.version).toBe(2);
	});

	it("follows an edit of a shared step for new Todos while the old version keeps its steps", async () => {
		const { store } = memory();
		const types = createTypes(store);

		await types.save(change);
		await types.save(draftFirst);
		await types.save({ ...change, steps: change.steps.map((one) => (one.id === "build" ? { ...one, prompt: "Build it better" } : one)) });

		const shared = (await types.newest("Draft first"))?.type.steps.find((one) => one.id === "build");

		expect(shared?.prompt).toBe("Build it better");
		expect(shared?.same).toEqual({ type: "Change", step: "build" });
	});

	it("gives its own copy when the step is edited inside, removed from, or missing in the other type", async () => {
		const types = createTypes(memory().store);

		await types.save(change);
		await types.save({ ...draftFirst, steps: draftFirst.steps.map((one) => (one.id === "review" ? { ...one, prompt: "Mine" } : one)) });
		expect((await types.newest("Draft first"))?.type.steps.find((one) => one.id === "review")?.same).toBeUndefined();

		await types.save(draftFirst);
		await types.save({ ...change, steps: change.steps.filter((one) => one.id !== "checks") });
		expect((await types.newest("Draft first"))?.type.steps.find((one) => one.id === "checks")).toMatchObject({ who: "GitHub" });
		expect((await types.newest("Draft first"))?.type.steps.find((one) => one.id === "checks")?.same).toBeUndefined();
	});
});

describe("hu204_unused_versions_are_dropped", () => {
	it("keeps the newest, the one Undo needs and those a Todo is on", async () => {
		const types = createTypes(memory().store);

		for (let at = 0; at < 4; at++) await types.save(findOut);

		await types.drop([{ name: "Find out", version: 1 }]);

		const kinds = (await types.learned()).kinds().versions;

		expect(Object.keys(kinds).sort()).toEqual(["Find out@1", "Find out@3", "Find out@4"]);
	});
});

describe("hu204_a_todo_keeps_its_version_across_a_restart", () => {
	it("finds the saved run's kind by its name and version, apart from the newest", async () => {
		const types = createTypes(memory().store);

		await types.save(findOut);
		await types.save({ ...findOut, steps: findOut.steps.filter((one) => one.id !== "pad") });

		const { named, versions } = (await types.learned()).kinds();
		const library = { kinds: named, versions, roles: {} };
		const run = { kind: "Find out", version: 1 };

		expect(kindAndVersion("Find out@1")).toEqual({ kind: "Find out", version: 1 });
		expect(kindAndVersion("fix")).toEqual({ kind: "fix" });
		expect(savedKind(library, run)).toBe(versions["Find out@1"]);
		expect(savedKind(library, run)).not.toBe(named["Find out"]);
		expect(savedKind(library, { ...run, version: undefined })).toBe(named["Find out"]);
	});
});

describe("hu204_name_precedence", () => {
	it("lets a file win over a learned type and a learned type over a shipped kind", async () => {
		const project = mkdtempSync(join(tmpdir(), "hum-"));
		const types = createTypes(memory().store);

		await types.save({ ...change, name: "fix" });
		await types.save({ ...change, name: "docs" });

		const learned = await types.learned();
		const shipped = loadLibrary(undefined);

		mkdirSync(join(project, ".hum", "kinds"), { recursive: true });
		writeFileSync(join(project, ".hum", "kinds", "docs.json"), JSON.stringify(shipped.kinds.check));

		const library = loadLibrary(project, learned);

		expect(library.kinds.fix).toEqual(learned.kinds().named.fix);
		expect(library.kinds.fix).not.toEqual(shipped.kinds.fix);
		expect(library.kinds.docs).toEqual(shipped.kinds.check);
		expect(library.kinds.feature).toEqual(shipped.kinds.feature);
	});
});

describe("hu204_own_kinds_still_run_and_may_be_picked", () => {
	it("re-reads when a learned type changes with no file changing", async () => {
		const types = createTypes(memory().store);
		const watch = watchLibrary(undefined, await types.learned());
		const before = watch.read();

		expect(watch.read()).toBe(before);

		await types.save(change);

		const after = watch.read();

		expect(after).not.toBe(before);
		expect(Object.keys(after.kinds)).toContain("Change");
		expect(after.kinds.fix).toBe(before.kinds.fix);
	});
});

describe("hu204_no_accepted_type_works_as_today", () => {
	it("adds no versions to a library with no accepted type", () => {
		expect(loadLibrary(undefined).versions).toBeUndefined();
	});
});
