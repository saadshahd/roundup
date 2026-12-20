import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";

/** An open question of hum on a Todo, and for a run-cap question the runs it counts. */
export type Wait = {
	readonly todo: number;
	readonly title: string;
	readonly text: string;
	readonly choices: readonly string[];
	readonly steps: readonly string[];
	readonly at: number;
	readonly step: string;
	readonly cap: { readonly runs: number } | undefined;
};

const answer = (todo: number, choice: string): Element => ({ kind: "button", label: choice, action: { name: "answer", args: {}, answer: { todo, choice } } });

const quiet = (todo: number): Element => ({ kind: "button", label: "Write a note", icon: "square-pen", action: { name: "ask", args: {}, ask: { item: String(todo) } } });

const stop = (todo: number): Element => ({ kind: "button", label: "Stop", icon: "square-stop", action: { name: "answer", args: {}, answer: { todo, choice: "Stop" } } });

type Icon = Extract<Element, { kind: "wait-row" }>["icon"];

type Tone = NonNullable<Extract<Element, { kind: "wait-row" }>["tone"]>;

type Chip = { text: string; tone: Tone };

/** HU88: a Todo hum owns, its state and the word that tells it. */
export type Row = {
	readonly todo: number;
	readonly title: string;
	readonly state: "stuck" | "running" | "queued" | "waiting" | "landed";
	/** The state's full text: HU88's word, HU89's reason, HU104's unlanded files. */
	readonly chip: string;
	/** HU117: the kind as one chart, lit along the run's path. */
	readonly chart?: Chart | undefined;
	/** HU114: the Agent the Todo's current step started, else the latest the run started. */
	readonly agent?: string | undefined;
	readonly kind?: string | undefined;
	readonly line?: number | undefined;
	readonly after?: string | undefined;
	/** HU104: the files a landed Todo's worktree holds that did not land. */
	readonly unlanded?: readonly string[] | undefined;
};

/** HU117: a statechart element without its tone, which the row's group gives. */
export type Chart = Omit<Extract<Element, { kind: "statechart" }>, "kind" | "tone">;

type Group = "stuck" | "asks" | Row["state"];

const GROUPS: readonly Group[] = ["stuck", "asks", "running", "queued", "waiting", "landed"];

const LOOK: Record<Group, { icon: Icon; tone: Tone }> = {
	stuck: { icon: "circle-x", tone: "fault" },
	asks: { icon: "message-circle-question", tone: "waiting" },
	running: { icon: "loader-circle", tone: "neutral" },
	queued: { icon: "clock", tone: "quiet" },
	waiting: { icon: "hourglass", tone: "quiet" },
	landed: { icon: "circle-check", tone: "pass" },
};

const chipOf = (group: Group, row: Row) => {
	if (group === "stuck") return { text: "stuck", tone: "fault" } satisfies Chip;

	if (group === "asks") return { text: "asks", tone: "waiting" } satisfies Chip;

	if (group === "landed" && row.unlanded !== undefined && row.unlanded.length > 0) return { text: "unlanded files", tone: "waiting" } satisfies Chip;

	return { text: row.chip, tone: "neutral" } satisfies Chip;
};

const addRow = (elements: Panel["elements"], row: Row, group: Group, wait: Wait | undefined): void => {
	const id = `wait-${row.todo}`;
	const { icon, tone } = LOOK[group];
	const runs = wait?.cap?.runs;
	const children: string[] = [];
	const buttons: [string, Element][] = [];
	const chip = chipOf(group, row);

	children.push(`${id}-title`);
	elements[`${id}-title`] = { kind: "heading", text: `#${row.todo} ${row.title}` };

	if (wait !== undefined) {
		children.push(`${id}-head`);
		elements[`${id}-head`] = { kind: "decision-head", question: wait.text };
	}

	children.push(`${id}-state`);
	elements[`${id}-state`] = { kind: "fact-row", icon, label: "State", glyph: "none", value: row.chip, mono: false };

	if (row.after !== undefined) {
		children.push(`${id}-after`);
		elements[`${id}-after`] = { kind: "fact-row", icon: "clock", label: "Waits for", glyph: "none", value: row.after, mono: false };
	}

	if (row.kind !== undefined) {
		children.push(`${id}-kind`);
		elements[`${id}-kind`] = { kind: "fact-row", icon: "list-checks", label: "Kind", glyph: "none", value: row.kind, mono: false };
	}

	if (runs !== undefined) {
		children.push(`${id}-cap`, `${id}-runs`);
		elements[`${id}-cap`] = { kind: "fact-row", icon: "gauge", label: "Run cap", glyph: "none", value: "reached", mono: false, note: "Project setting", tone: "amber" };
		elements[`${id}-runs`] = { kind: "fact-row", icon: "history", label: "Runs", glyph: "none", value: String(runs), mono: false, note: "since your last answer" };
	}

	const agent = row.agent;

	if (wait !== undefined && runs !== undefined) {
		buttons.push([`${id}-continue`, answer(row.todo, "Continue")], [`${id}-stop`, stop(row.todo)]);
	} else if (wait !== undefined) {
		wait.choices.forEach((choice, index) => buttons.push([`${id}-choice-${index}`, answer(row.todo, choice)]));
		buttons.push([`${id}-note`, quiet(row.todo)]);
	} else if (group === "queued" && row.after !== undefined) {
		buttons.push([`${id}-start`, answer(row.todo, "Start next")], [`${id}-note`, quiet(row.todo)]);
	} else if (agent !== undefined && (group === "running" || group === "landed")) {
		buttons.push([`${id}-open`, { kind: "button", label: "Open Agent", action: { name: "open", args: {}, open: { agent } } }], [`${id}-note`, quiet(row.todo)]);
	} else {
		buttons.push([`${id}-note`, quiet(row.todo)]);
	}

	children.push(`${id}-actions`);
	elements[`${id}-actions`] = { kind: "action-bar", default: buttons[0]?.[0] ?? "", children: buttons.map(([key]) => key) };

	for (const [key, button] of buttons) elements[key] = button;

	if (row.chart !== undefined) {
		const tone = group === "stuck" ? "red" : group === "asks" ? "amber" : group === "running" ? "accent" : undefined;
		const chart: Element = { kind: "statechart", ...row.chart };

		if (row.chart.current !== undefined && tone !== undefined) chart.tone = tone;

		children.push(`${id}-chart`);
		elements[`${id}-chart`] = chart;
	}

	elements[`${id}-chip`] = { kind: "chip", text: chip.text, tone: chip.tone };
	elements[id] = { kind: "wait-row", icon, tone, title: `#${row.todo} ${row.title}`, chip: `${id}-chip`, children };
};

const joined = (todos: readonly number[]): string => {
	const names = todos.map((todo) => `#${todo}`);

	return names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
};

type Part = Extract<Element, { kind: "sentence" }>["parts"][number];

/** Line two: its clauses joined by ` · `, each `#<n>` outside brackets a link to its row. */
const lineOf = (clauses: readonly (readonly Part[])[]): Part[] => {
	const parts: Part[] = [];

	clauses.forEach((clause, index) => {
		if (index > 0) parts.push({ text: " · " });

		parts.push(...clause);
	});
	parts.push({ text: "." });

	return parts.reduce<Part[]>((merged, part) => {
		const before = merged.at(-1);

		if (before !== undefined && before.link === undefined && part.link === undefined && before.tone === part.tone) merged[merged.length - 1] = { ...before, text: before.text + part.text };
		else merged.push(part);

		return merged;
	}, []);
};

const clauseOf = (label: string, rows: readonly Row[], note: (row: Row) => string): Part[] =>
	rows.flatMap((row, index): Part[] => [{ text: index === 0 ? `${label} ` : ", " }, { text: `#${row.todo}`, link: `wait-${row.todo}` }, ...(note(row) === "" ? [] : [{ text: note(row) }])]);

/** HU114: line one names who needs the user, line two the rest, then one list of rows; HU90's one line when hum owns nothing. */
export const panelOf = (waits: readonly Wait[], rows: readonly Row[]): Panel => {
	if (rows.length === 0 && waits.length === 0) return { root: "root", elements: { root: { kind: "stack", children: ["empty"] }, empty: { kind: "text", text: "hum builds the Todos you give it, one step at a time." } } };

	const asked = new Map(waits.map((each) => [each.todo, each]));
	const all = [...rows, ...waits.flatMap((each): Row[] => (rows.some((row) => row.todo === each.todo) ? [] : [{ todo: each.todo, title: each.title, state: "queued", chip: "queued" }]))];
	const groupOf = (row: Row): Group => (row.state === "stuck" ? "stuck" : asked.has(row.todo) ? "asks" : row.state);
	const sorted = all.map((row) => ({ row, group: groupOf(row) })).toSorted((a, b) => GROUPS.indexOf(a.group) - GROUPS.indexOf(b.group) || (a.row.line ?? 0) - (b.row.line ?? 0) || a.row.todo - b.row.todo);
	const of = (group: Group): Row[] => sorted.flatMap((each) => (each.group === group ? [each.row] : []));
	const needing = sorted.flatMap((each) => (each.group === "stuck" || each.group === "asks" ? [each.row.todo] : []));
	const landed = of("landed").length;
	const elements: Panel["elements"] = {};

	elements.lead = { kind: "heading", text: needing.length === 0 ? "Nothing needs you." : `${joined(needing)} ${needing.length === 1 ? "needs" : "need"} you.`, tone: needing.length === 0 ? "text" : "amber" };

	const wait = (row: Row): string => (row.chip.startsWith("waits on ") ? ` (${row.chip})` : "");

	const clauses = [
		clauseOf("Running", of("running"), (row) => ` at ${row.chip}`),
		clauseOf("Queued", of("queued"), () => ""),
		clauseOf("Waiting", of("waiting"), wait),
		...(landed === 0 ? [] : [[{ text: `${landed} landed` }]]),
	].filter((clause) => clause.length > 0);

	const children = ["lead"];

	if (clauses.length > 0) {
		elements.line = { kind: "sentence", parts: lineOf(clauses) };
		children.push("line");
	}

	for (const { row, group } of sorted) {
		addRow(elements, row, group, asked.get(row.todo));
		children.push(`wait-${row.todo}`);
	}

	elements.root = { kind: "stack", children };

	return { root: "root", elements };
};
