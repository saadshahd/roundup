import { writeFile } from "node:fs/promises";
import { panelOf, READING } from "../src/panel.ts";
import { raw, readOf } from "./site.ts";

const LONG = "a word ".repeat(40);

const oz = { accountId: "other", displayName: LONG };

const agent = { id: "7", name: LONG, state: "waiting", branch: LONG };

export const drawn = async () => {
	const read = await readOf({
		sprints: [{ name: LONG, endDate: "2026-12-30T12:00:00.000Z", tickets: [raw("A-1", "To Do", "new", { summary: LONG, assignee: oz }), raw("A-2", LONG, "indeterminate"), raw("A-3", "Done", "done")] }],
		backlog: Array.from({ length: 65 }, (_, index) => raw(`A-${index + 10}`, "To Do", "new", index === 0 ? { summary: LONG, assignee: oz } : {})),
	});

	return [
		READING,
		panelOf({ failure: { kind: "failed", line: LONG } }),
		...(["board", "backlog"] as const).map((part) => panelOf({ read, part, filter: "all", linked: { "A-1": agent, "A-10": agent }, ticked: new Set(["A-10"]), agents: [agent], notice: LONG })),
		panelOf({ read: await readOf({ sprints: [], backlog: [] }), part: "board", filter: "mine", linked: {}, ticked: new Set() }),
	];
};

if (import.meta.main) await writeFile(new URL("panels.json", import.meta.url), `${JSON.stringify(await drawn())}\n`);
