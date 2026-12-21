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

export const LADDER = ["Talk", "Plan", "Build", "Check", "Review", "Land"] as const;

export type Turn = "stuck" | "you" | "agent" | "hum";

export type Row = {
	readonly todo: number;
	readonly title: string;
	readonly place: "running" | "queued" | "waiting" | "landed";
	readonly turn: Turn | undefined;
	readonly rung: number;
	readonly skipped: boolean;
	readonly chip: string | undefined;
	readonly after: string | undefined;
	readonly line: number | undefined;
	readonly cause: string | undefined;
	readonly agents: Readonly<Record<number, string>>;
	readonly step: string | undefined;
	readonly wait: Wait | undefined;
	readonly review: boolean;
	readonly unlanded: readonly string[];
	readonly files?: readonly string[] | undefined;
};

type Part = Extract<Element, { kind: "sentence" }>["parts"][number];

const WORD = { stuck: "stuck", you: "you", agent: "Agent", hum: "hum" } as const;

const REBUILDS = ["Run again", "Restart"];

const TONE = { stuck: "red", you: "amber", agent: "accent", hum: "text" } as const;

const ORDER = ["stuck", "you", "agent", "hum", "queued", "waiting", "landed"] as const;

const stageOf = (row: Row): (typeof ORDER)[number] => (row.place === "running" ? (row.turn ?? "agent") : row.place);

type Button = Extract<Element, { kind: "button" }>;

const button = (label: string, action: Button["action"], icon?: Button["icon"]): Element => {
	const made: Button = { kind: "button", label, action };

	if (icon !== undefined) made.icon = icon;

	return made;
};

const answer = (todo: number, choice: string, label = choice): Element => button(label, { name: "answer", args: {}, answer: { todo, choice } });

const click = (name: string, todo: number, label: string, icon: Extract<Element, { kind: "button" }>["icon"]): Element => button(label, { name, args: { todo } }, icon);

const open = (agent: string, label: string, icon: Extract<Element, { kind: "button" }>["icon"] = "square-terminal"): Element => button(label, { name: "open", args: {}, open: { agent } }, icon);

const latest = (row: Row): string | undefined => Object.entries(row.agents).toSorted(([a], [b]) => Number(a) - Number(b)).at(-1)?.[1];

const stop = (todo: number): Element => click("hum.stop", todo, "Stop", "square-stop");

const partsOf = (text: string): Part[] => text.split("`").map((piece, index): Part => (index % 2 === 1 ? { text: piece, mono: true } : { text: piece })).filter((part) => part.text !== "");

const trackOf = (row: Row): Element => {
	const landed = row.place === "landed";
	const at = Math.min(row.rung, LADDER.length - 1);
	const turn = row.turn;

	const made: Extract<Element, { kind: "step-track" }> = {
		kind: "step-track",
		steps: [...LADDER],
		at,
		passed: LADDER.flatMap((_name, index) => (index < at && !(row.skipped && index === 0) ? [index] : [])),
		actions: LADDER.map((_name, index) => (row.agents[index] === undefined || index > row.rung && !landed ? null : { name: "open", args: {}, open: { agent: row.agents[index] } })),
		tone: landed ? "green" : turn === undefined ? "text" : TONE[turn],
		label: landed || turn === undefined ? "" : WORD[turn],
	};

	if (row.skipped) made.skipped = [0];

	return made;
};

const diff = (id: string, row: Row): [string, Element][] => {
	const agent = latest(row);

	return agent === undefined ? [] : [[`${id}-diff`, open(agent, "Diff", "file-diff")]];
};

const addRow = (elements: Panel["elements"], row: Row): void => {
	const id = `wait-${row.todo}`;
	const children: string[] = [`${id}-title`];
	const buttons: [string, Element][] = [];
	const tracked = row.place === "landed" || row.place === "running";
	const stage = stageOf(row);
	const now = row.agents[row.rung];
	const tone = stage === "stuck" ? "fault" : stage === "you" ? "waiting" : stage === "landed" ? "pass" : "neutral";

	elements[`${id}-title`] = { kind: "heading", text: `#${row.todo} ${row.title}` };

	if (row.cause !== undefined) {
		children.push(`${id}-cause`);
		elements[`${id}-cause`] = { kind: "sentence", parts: partsOf(row.cause) };
	}

	if (row.files !== undefined && row.files.length > 0) {
		children.push(`${id}-files`);
		elements[`${id}-files`] = { kind: "sentence", parts: row.files.flatMap((path, index): Part[] => [...(index === 0 ? [] : [{ text: " " }]), { text: path, mono: true }]) };
	}

	if (row.unlanded.length > 0) {
		children.push(`${id}-unlanded`);
		elements[`${id}-unlanded`] = { kind: "sentence", parts: [{ text: "The worktree holds unlanded changes: ", tone: "amber" }, ...row.unlanded.flatMap((path, index): Part[] => [...(index === 0 ? [] : [{ text: " " }]), { text: path, mono: true }])] };
	}

	if (row.after !== undefined) {
		children.push(`${id}-after`);
		elements[`${id}-after`] = { kind: "text", text: row.after };
	}

	if (tracked) {
		children.push(`${id}-track`);
		elements[`${id}-track`] = trackOf(row);
	}

	if (row.place === "queued" && row.after !== undefined) buttons.push([`${id}-start`, answer(row.todo, "Start next")], [`${id}-leave`, click("hum.stop", row.todo, "Take it out of hum's line", "square-stop")]);
	else if (stage === "you" && row.wait !== undefined && row.review) buttons.push([`${id}-approve`, answer(row.todo, "Approve", "Approve and land")], ...diff(id, row), [`${id}-changes`, button("Ask for changes", { name: "ask", args: {}, ask: { item: String(row.todo) } }, "message-square-diff")]);
	else if (stage === "you" && row.wait !== undefined) row.wait.choices.forEach((choice, index) => buttons.push([`${id}-choice-${index}`, answer(row.todo, choice)]));
	else if (stage === "you" && now !== undefined) buttons.push([`${id}-answer`, open(now, "Answer the Agent")]);
	else if (stage === "stuck" && row.wait !== undefined) row.wait.choices.forEach((choice, index) => buttons.push([`${id}-choice-${index}`, answer(row.todo, choice, REBUILDS.includes(choice) ? "Rebuild on main" : choice)]));
	else if (stage === "landed") buttons.push([`${id}-clear`, click("hum.clear", row.todo, "Clear", "circle-x")]);

	if (row.place === "running" && now !== undefined && row.step !== undefined && stage !== "stuck") buttons.push([`${id}-terminal`, open(now, `${row.step} Agent`)]);

	if (stage === "hum" && latest(row) !== undefined) buttons.push([`${id}-output`, open(latest(row) ?? "", "Check output", "list-checks")]);

	if (stage === "agent" || stage === "hum" || stage === "you" && !row.review && row.wait === undefined) buttons.push([`${id}-stop`, stop(row.todo)]);

	if (buttons.length > 0) {
		children.push(`${id}-actions`);
		elements[`${id}-actions`] = { kind: "action-bar", default: buttons.find(([key]) => /-(start|approve|answer|choice-0|clear)$/.test(key))?.[0] ?? buttons[0]?.[0] ?? "", children: buttons.map(([key]) => key) };

		for (const [key, element] of buttons) elements[key] = element;
	}

	if (!tracked && row.chip !== undefined) {
		elements[`${id}-chip`] = { kind: "chip", text: row.chip, tone: "neutral" };
		elements[id] = { kind: "wait-row", icon: "clock", tone, title: `#${row.todo} ${row.title}`, chip: `${id}-chip`, children };
	} else elements[id] = { kind: "wait-row", icon: "clock", tone, title: `#${row.todo} ${row.title}`, track: `${id}-track`, children };
};

export const panelOf = (rows: readonly Row[]): Panel => {
	const elements: Panel["elements"] = {
		add: { kind: "input", label: "Give hum a Todo", name: "title" },
		"add-go": button("Add", { name: "hum.add", args: {} }),
	};

	const children = ["add", "add-go"];

	if (rows.length === 0) {
		elements.empty = { kind: "heading", text: "No Todos for hum yet" };
		elements["empty-line"] = { kind: "text", text: "hum builds what you give it." };
		children.push("empty", "empty-line");
	}

	for (const row of rows.toSorted((a, b) => ORDER.indexOf(stageOf(a)) - ORDER.indexOf(stageOf(b)) || (a.line ?? 0) - (b.line ?? 0) || a.todo - b.todo)) {
		addRow(elements, row);
		children.push(`wait-${row.todo}`);
	}

	elements.root = { kind: "stack", children };

	return { root: "root", elements };
};
