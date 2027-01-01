import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { FactLine } from "../../../packages/contracts/generated/extension_board/FactLine";
import type { PathMark } from "../../../packages/contracts/generated/extension_board/PathMark";
import { askIds, type SkipAsk } from "./skip.ts";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";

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

export type Turn = "stuck" | "you" | "agent" | "hum";

export type Row = {
	readonly todo: number;
	readonly partOf?: number | undefined;
	readonly title: string;
	readonly place: "running" | "queued" | "waiting" | "landed" | "stopped";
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
	readonly files?: readonly { readonly path: string; readonly added: number; readonly removed: number }[] | undefined;
	readonly fixing?: string | undefined;
	readonly pr?: number | undefined;
	readonly unreviewed?: boolean | undefined;
	readonly note?: string | undefined;
	readonly kindName?: string | undefined;
	readonly made?: readonly string[] | undefined;
	readonly madeLink?: string | undefined;
	readonly pick?: { readonly options: readonly string[]; readonly value: string | undefined; readonly why: string; readonly off: boolean } | undefined;
	readonly now?: string | undefined;
	readonly path?: readonly PathStep[] | undefined;
	readonly facts?: readonly FactLine[] | undefined;
	readonly since?: number | undefined;
	readonly endedAt?: number | undefined;
	readonly finished?: boolean | undefined;
	readonly late?: boolean | undefined;
	readonly skipAsk?: SkipAsk | undefined;
	readonly odds?: { readonly verdict: string; readonly tone: "text" | "amber" | "red" | "accent" | "green"; readonly bar?: { readonly done: number; readonly total: number }; readonly ratio?: string; readonly note?: string } | undefined;
	readonly branch?: string | undefined;
	readonly deleting?: boolean | undefined;
};

type Part = Extract<Element, { kind: "sentence" }>["parts"][number];

const WORD = { stuck: "stuck", you: "you", agent: "Agent", hum: "hum" } as const;

const REBUILDS = ["Run again", "Restart"];

const TONE = { stuck: "red", you: "amber", agent: "accent", hum: "text" } as const;

const ORDER = ["stuck", "you", "agent", "hum", "queued", "waiting", "landed", "stopped"] as const;

const stageOf = (row: Row): (typeof ORDER)[number] => (row.place === "running" ? (row.turn ?? "agent") : row.place);

const MINUS = "\u2212";

type Button = Extract<Element, { kind: "button" }>;

const button = (label: string, action: Button["action"], icon?: Button["icon"]): Element => {
	const made: Button = { kind: "button", label, action };

	if (icon !== undefined) made.icon = icon;

	return made;
};

const answer = (todo: number, choice: string, label = choice, icon?: Button["icon"]): Element => button(label, { name: "answer", args: {}, answer: { todo, choice } }, icon);

const click = (name: string, todo: number, label: string, icon: Extract<Element, { kind: "button" }>["icon"]): Element => button(label, { name, args: { todo } }, icon);

const open = (agent: string, label: string, icon: Extract<Element, { kind: "button" }>["icon"] = "square-terminal"): Element => button(label, { name: "open", args: {}, open: { agent } }, icon);

const latest = (row: Row): string | undefined => Object.entries(row.agents).toSorted(([a], [b]) => Number(a) - Number(b)).at(-1)?.[1];

const stop = (todo: number): Element => click("hum.stop", todo, "Stop", "circle-stop");

const partsOf = (text: string): Part[] => text.split("`").map((piece, index): Part => (index % 2 === 1 ? { text: piece, mono: true } : { text: piece })).filter((part) => part.text !== "");

const trackOf = (row: Row): Element => {
	const path = row.path ?? [];
	const steps = path.length > 0 ? path.map((step) => step.name) : ["Asked"];
	const landed = row.place === "landed" && row.unreviewed !== true;
	const turn = row.turn;
	const at = Math.max(0, path.findIndex((step) => step.mark === "now" || step.mark === "now-yours" || step.mark === "failed"));

	const made: Extract<Element, { kind: "step-track" }> = {
		kind: "step-track",
		steps,
		at: landed || row.place === "landed" ? steps.length - 1 : at,
		passed: path.flatMap((step, index) => (step.mark === "done" ? [index] : [])),
		actions: path.map((step) => step.action ?? null),
		tone: landed ? "green" : turn === undefined ? "text" : TONE[turn],
		label: landed || turn === undefined ? "" : WORD[turn],
	};

	return made;
};

const diff = (id: string, row: Row): [string, Element][] => {
	const agent = latest(row);

	return agent === undefined ? [] : [[`${id}-diff`, open(agent, "Diff", "diff")]];
};

const filesOf = (id: string, elements: Panel["elements"], files: NonNullable<Row["files"]>): string[] =>
	files.map(({ path, added, removed }, index) => {
		elements[`${id}-file-${index}`] = { kind: "sentence", parts: [{ text: `+${added}`, tone: "green", mono: true }, removed === 0 ? { text: " ", mono: true } : { text: ` ${MINUS}${removed} `, tone: "red", mono: true }, { text: path, mono: true }] };

		return `${id}-file-${index}`;
	});

const MOST_SEGMENTS = 4;

const pickElements = (id: string, elements: Panel["elements"], todo: number, pick: NonNullable<Row["pick"]>, now: string | undefined): string[] => {
	const made: string[] = [];
	const [only] = pick.options;

	if (pick.options.length === 1 && only !== undefined) elements[`${id}-pick`] = { kind: "text", text: only };
	else if (pick.options.length > MOST_SEGMENTS) {
		elements[`${id}-pick`] = { kind: "select", label: "Type", name: `pick-${todo}`, options: pick.options.map((option) => ({ id: option, label: option })), value: pick.value ?? null, action: { name: "hum.pick-type", args: { todo } } };
	} else {
		const segments = pick.options.map((option) => ({ id: `${id}-type-${option}`, label: option, action: { name: "hum.pick-type", args: { todo, type: option } } }));

		elements[`${id}-pick`] = { kind: "segments", label: "Type", value: pick.value === undefined ? "" : `${id}-type-${pick.value}`, off: pick.off, segments };
	}

	made.push(`${id}-pick`);

	if (pick.why !== "" && pick.why !== now) {
		elements[`${id}-pick-why`] = { kind: "text", text: pick.why, quiet: true };
		made.push(`${id}-pick-why`);
	}

	return made;
};

const CHUNK = 200;

const detailsOf = (elements: Panel["elements"], children: string[], id: string, row: Row): void => {
	const inside: string[] = [];
	const facts = [...(row.facts ?? [])];
	const odds = row.odds;

	if (odds !== undefined) facts.push({ label: "Odds", value: [odds.verdict, odds.ratio].filter((part) => part !== undefined).join("  "), tone: odds.tone === "text" ? null : odds.tone });

	if (facts.length > 0) {
		inside.push(`${id}-facts`);
		elements[`${id}-facts`] = { kind: "facts", rows: facts };
	}

	if (odds?.bar !== undefined) {
		inside.push(`${id}-odds-bar`);
		elements[`${id}-odds-bar`] = { kind: "progress", done: odds.bar.done, total: odds.bar.total, label: `${odds.bar.done} of ${odds.bar.total} landed` };
	}

	if (odds?.note !== undefined) {
		inside.push(`${id}-odds-note`);
		elements[`${id}-odds-note`] = { kind: "text", text: odds.note, quiet: true };
	}

	if (row.branch !== undefined) {
		inside.push(`${id}-branch-label`, `${id}-branch`);
		elements[`${id}-branch-label`] = { kind: "text", text: "Branch", quiet: true };
		elements[`${id}-branch`] = { kind: "value-chip", text: row.branch, tone: "text", copy: true };
	}

	for (let at = 0; at * CHUNK < row.title.length && row.title.length > CHUNK; at++) {
		inside.push(`${id}-full-${at}`);
		elements[`${id}-full-${at}`] = { kind: "text", text: row.title.slice(at * CHUNK, (at + 1) * CHUNK) };
	}

	if (row.place === "stopped" || row.place === "landed") {
		inside.push(`${id}-untouched`);
		elements[`${id}-untouched`] = { kind: "text", text: "Branch stays untouched", quiet: true };

		if (row.deleting === true) {
			inside.push(`${id}-delete-ask`, `${id}-delete-bar`);
			elements[`${id}-delete-ask`] = { kind: "text", text: `Delete Todo #${row.todo}? Branch stays.` };
			elements[`${id}-delete-do`] = button("Delete", { name: "hum.delete-do", args: { todo: row.todo } });
			elements[`${id}-delete-cancel`] = button("Keep", { name: "hum.delete-cancel", args: { todo: row.todo } });
			elements[`${id}-delete-bar`] = { kind: "action-bar", default: "", children: [`${id}-delete-do`, `${id}-delete-cancel`] };
		} else {
			inside.push(`${id}-delete`);
			elements[`${id}-delete`] = button(`Delete Todo #${row.todo}`, { name: "hum.delete-ask", args: { todo: row.todo } });
		}
	}

	if (inside.length === 0) return;

	const preview = [odds?.ratio, row.branch].filter((part) => part !== undefined).join(" · ");

	children.push(`${id}-details`);
	elements[`${id}-details`] = { kind: "details", summary: preview === "" ? "Details" : `Details · ${preview}`, children: inside };
};

const PR_LINE = /^PR (#\d+): (.*)$/;

const madeRow = (line: string, url: string | undefined): FactLine => {
	const pr = PR_LINE.exec(line);

	if (pr?.[1] !== undefined && pr[2] !== undefined && url !== undefined) return { label: "PR", value: pr[2], link: { text: pr[1], url } };

	return { label: line.split(": ")[0] ?? line, value: line.split(": ").slice(1).join(": ") };
};

const addRow = (elements: Panel["elements"], row: Row): void => {
	const id = `wait-${row.todo}`;
	const children: string[] = [];
	const buttons: [string, Element][] = [];
	const tracked = row.place === "landed" || row.place === "running";
	const stage = stageOf(row);
	const now = row.agents[row.rung];
	const tone = stage === "stuck" ? "fault" : stage === "you" ? "waiting" : stage === "landed" && row.unreviewed !== true ? "pass" : stage === "stopped" ? "quiet" : "neutral";
	let primary = "";

	if (row.pick === undefined && row.kindName !== undefined && row.kindName !== "") {
		children.push(`${id}-kind`);
		elements[`${id}-kind`] = { kind: "text", text: row.kindName };
	}

	children.push(`${id}-title`);
	elements[`${id}-title`] = { kind: "heading", text: row.title };

	if (row.pick !== undefined) children.push(...pickElements(id, elements, row.todo, row.pick, row.now));

	if (tracked) elements[`${id}-track`] = trackOf(row);

	if (row.now !== undefined) {
		children.push(`${id}-now`);
		elements[`${id}-now`] = { kind: "sentence", parts: partsOf(row.now) };
	}

	if (row.made !== undefined && row.made.length > 0) {
		children.push(`${id}-made`);
		elements[`${id}-made`] = { kind: "facts", rows: row.made.map((line) => madeRow(line, row.madeLink)) };
		elements[`${id}-made-heading`] = { kind: "heading", text: "Work already made" };
		children.splice(children.indexOf(`${id}-made`), 0, `${id}-made-heading`);
	}

	if (row.cause !== undefined) {
		children.push(`${id}-cause`);
		elements[`${id}-cause`] = { kind: "sentence", parts: partsOf(row.cause) };
	}

	if (row.files !== undefined && row.files.length > 0) children.push(...filesOf(id, elements, row.files));

	if (row.unlanded.length > 0) {
		children.push(`${id}-unlanded`);
		elements[`${id}-unlanded`] = { kind: "sentence", parts: [{ text: "The worktree holds unlanded changes: ", tone: "amber" }, ...row.unlanded.flatMap((path, index): Part[] => [...(index === 0 ? [] : [{ text: " " }]), { text: path, mono: true }])] };
	}

	if (row.unreviewed === true) {
		children.push(`${id}-unreviewed`);
		elements[`${id}-unreviewed`] = { kind: "sentence", parts: [{ text: "Merged, not reviewed", tone: "amber" }] };
	}

	if (row.note !== undefined) {
		children.push(`${id}-note`);
		elements[`${id}-note`] = { kind: "text", text: row.note };
	}

	if (row.after !== undefined) {
		children.push(`${id}-after`);
		elements[`${id}-after`] = { kind: "text", text: row.after };
	}

	if (stage === "stopped") {
		buttons.push([`${id}-give-back`, click("hum.give-back", row.todo, "Give it back to hum", "undo-2")], [`${id}-clear`, click("hum.clear", row.todo, "Clear", "x")]);
	} else if (row.place === "queued" && row.after !== undefined) {
		buttons.push([`${id}-leave`, click("hum.stop", row.todo, "Take it out of hum's line", "circle-stop")], [`${id}-start`, answer(row.todo, "Start next")]);
		primary = `${id}-start`;
	} else if (stage === "you" && row.pick !== undefined && row.pick.value === undefined) {
		primary = "";
	} else if (stage === "you" && row.wait !== undefined && row.review) {
		buttons.push(...diff(id, row), [`${id}-changes`, button("Ask for changes", { name: "ask", args: {}, ask: { item: String(row.todo) } }, "message-circle")], [`${id}-approve`, answer(row.todo, "Approve", "Approve and land")]);
		primary = `${id}-approve`;
	} else if (stage === "you" && row.wait !== undefined) {
		row.wait.choices.forEach((choice, index) => buttons.push([`${id}-choice-${index}`, answer(row.todo, choice)]));
		primary = `${id}-choice-0`;
	} else if (stage === "you" && now !== undefined) {
		buttons.push([`${id}-answer`, open(now, "Answer the Agent")]);
		primary = `${id}-answer`;
	} else if (stage === "stuck" && row.wait !== undefined) {
		if (now !== undefined) buttons.push([`${id}-terminal`, open(now, `${row.step ?? ""} Agent`, "square-terminal")]);

		row.wait.choices.forEach((choice, index) => buttons.push(REBUILDS.includes(choice) ? [`${id}-choice-${index}`, answer(row.todo, choice, "Rebuild on main")] : [`${id}-choice-${index}`, answer(row.todo, choice, choice, choice === "Stop" ? "circle-stop" : undefined)]));
		primary = buttons.find(([key]) => key.includes("-choice-") && REBUILDS.includes(row.wait?.choices[Number(key.split("-").at(-1))] ?? ""))?.[0] ?? "";
	} else if (stage === "landed") buttons.push([`${id}-clear`, click("hum.clear", row.todo, "Clear", "x")]);

	if (row.place === "running" && now !== undefined && row.step !== undefined && stage !== "stuck" && !row.review) buttons.push([`${id}-terminal`, open(now, `${row.step} Agent`)]);

	if (stage === "hum" && row.rung === 3 && latest(row) !== undefined) buttons.push([`${id}-output`, open(latest(row) ?? "", "Check output", "scroll-text")]);

	if (stage === "agent" || stage === "hum" && (row.rung === 3 || row.pr !== undefined) || stage === "you" && !row.review && row.wait === undefined) buttons.push([`${id}-stop`, stop(row.todo)]);

	if (buttons.length > 0) {
		children.push(`${id}-actions`);
		elements[`${id}-actions`] = { kind: "action-bar", default: primary, children: buttons.map(([key]) => key) };

		for (const [key, element] of buttons) elements[key] = element;
	}

	detailsOf(elements, children, id, row);

	if (row.path !== undefined && row.path.length > 0) {
		children.push(`${id}-path`);
		elements[`${id}-path`] = { kind: "path", steps: [...row.path], joined: true };

		if (row.skipAsk !== undefined) {
			const ids = askIds(row.todo);
			const args = { todo: row.todo, step: row.skipAsk.step };

			if (row.skipAsk.warning !== undefined) elements[ids.warning] = { kind: "text", text: row.skipAsk.warning };

			elements[ids.why] = { kind: "input", label: "Why? Shown on the path", name: "why" };
			const named = row.path.find((step) => step.id === row.skipAsk?.step)?.name;

			elements[ids.go] = button(named === undefined ? "Skip it" : `Skip ${named}`, { name: "hum.skip-do", args });
			elements[ids.cancel] = button("Keep it", { name: "hum.skip-cancel", args });
			elements[ids.bar] = { kind: "action-bar", default: ids.go, children: [ids.go, ids.cancel] };
		}
	}

	if (!tracked && row.chip !== undefined) {
		elements[`${id}-chip`] = { kind: "chip", text: row.chip, tone: "neutral" };
		elements[`${id}-line`] = { kind: "step-track", steps: ["Asked"], at: 0, passed: [], label: "" };
		elements[id] = { kind: "wait-row", icon: "clock", tone, title: `#${row.todo} ${row.title}${row.partOf === undefined ? "" : `, part of #${row.partOf}`}`, chip: `${id}-chip`, track: `${id}-line`, children };
	} else elements[id] = { kind: "wait-row", icon: "clock", tone, title: `#${row.todo} ${row.title}${row.partOf === undefined ? "" : `, part of #${row.partOf}`}`, track: `${id}-track`, children };
};

const DAY = 86_400_000;

const startOfYesterday = (now: number): number => {
	const day = new Date(now);

	day.setHours(0, 0, 0, 0);

	return day.getTime() - DAY;
};

const MARK = { stuck: "failed", you: "now-yours", agent: "now", hum: "now" } as const;

const holderOf = (row: Row): string | undefined => {
	const stage = stageOf(row);

	return stage === "you" ? "You" : stage === "hum" ? "hum" : stage === "agent" ? `${row.step ?? ""} Agent`.trim() : stage === "stuck" ? "You" : undefined;
};

const markOf = (row: Row): PathMark => {
	const stage = stageOf(row);

	return stage === "stuck" || stage === "you" || stage === "agent" || stage === "hum" ? MARK[stage] : stage === "landed" && row.unreviewed !== true ? "done" : "next";
};

const FOLDS = ["moving", "queued", "landed since yesterday", "merged, not reviewed", "dropped", "finished"] as const;

const foldOf = (row: Row): (typeof FOLDS)[number] | undefined => {
	const stage = stageOf(row);

	if (stage === "stuck" || stage === "you") return undefined;

	if (stage === "agent" || stage === "hum") return "moving";

	if (stage === "queued" || stage === "waiting") return "queued";

	if (stage === "stopped") return "dropped";

	return row.unreviewed === true ? "merged, not reviewed" : row.finished === true ? "finished" : "landed since yesterday";
};

const listed = (row: Row, now: number): boolean => (row.place !== "landed" && row.place !== "stopped") || row.unreviewed === true || row.endedAt === undefined || row.endedAt >= startOfYesterday(now);

const PAGE = 6;

const MAX_LABEL = 200;

const cut = (text: string): string => (text.length > MAX_LABEL ? `${text.slice(0, MAX_LABEL - 1)}…` : text);

const fit = (elements: Panel["elements"]): void => {
	for (const element of Object.values(elements)) {
		if (element.kind === "heading" || element.kind === "text" || element.kind === "chip") element.text = cut(element.text);
		else if (element.kind === "wait-row") {
			element.title = cut(element.title);

			if (element.sentence != null) element.sentence = cut(element.sentence);
		} else if (element.kind === "details") element.summary = cut(element.summary);
		else if (element.kind === "fold") element.heading = cut(element.heading);
		else if (element.kind === "button") element.label = cut(element.label);
		else if (element.kind === "sentence") for (const part of element.parts) part.text = cut(part.text);
		else if (element.kind === "facts") element.rows = element.rows.map((fact) => ({ ...fact, value: cut(fact.value) }));
	}
};

const pageOf = (asked: number | undefined, length: number): number => Math.min(asked ?? 0, Math.max(0, Math.ceil(length / PAGE) - 1));

export const panelOf = (rows: readonly Row[], now: number = Date.now(), pages: Readonly<Record<string, number>> = {}): Panel => {
	const shown = rows.filter((each) => listed(each, now)).toSorted((a, b) => ORDER.indexOf(stageOf(a)) - ORDER.indexOf(stageOf(b)) || (a.line ?? 0) - (b.line ?? 0) || a.todo - b.todo);
	const needs = shown.filter((row) => foldOf(row) === undefined);

	const elements: Panel["elements"] = {
		head: { kind: "heading", text: needs.length === 0 ? "Nothing needs you" : `${needs.length} ${needs.length === 1 ? "needs" : "need"} you` },
		add: { kind: "input", label: "Give Hum a Todo", name: "title" },
		"add-go": button("Add", { name: "hum.add", args: {} }),
	};

	const children = ["head", "add", "add-go"];

	if (rows.length === 0) {
		elements.empty = { kind: "heading", text: "Give Hum something to do" };
		elements["empty-line"] = { kind: "text", text: "Hum picks the type of work and shows its path here." };
		children.push("empty", "empty-line");
	}

	const place = (row: Row): void => {
		addRow(elements, row);

		const wait = elements[`wait-${row.todo}`];

		if (wait?.kind === "wait-row") {
			const holder = holderOf(row);

			wait.mark = markOf(row);

			if (row.now !== undefined) wait.sentence = row.now;

			if (holder !== undefined) wait.holder = row.late === true ? `${holder} · late` : holder;

			if (row.since !== undefined) wait.age = row.since;
		}
	};

	const pagedNeeds = needs.length > PAGE;
	const needsPage = pageOf(pages.needs, needs.length);
	const seenNeeds = pagedNeeds ? needs.slice(needsPage * PAGE, (needsPage + 1) * PAGE) : needs;

	for (const row of seenNeeds) {
		place(row);
		children.push(`wait-${row.todo}`);
	}

	if (pagedNeeds && needsPage * PAGE + PAGE < needs.length) {
		elements["needs-older"] = button("Show older", { name: "hum.older", args: { group: "needs" } });
		children.push("needs-older");
	}

	if (pagedNeeds && needsPage > 0) {
		elements["needs-newest"] = button("Show newest", { name: "hum.newest", args: { group: "needs" } });
		children.push("needs-newest");
	}

	for (const heading of FOLDS) {
		const members = shown.filter((row) => foldOf(row) === heading);

		if (members.length === 0) continue;

		const paged = members.length > PAGE;
		const page = pageOf(pages[heading], members.length);
		const seen = paged ? members.slice(page * PAGE, (page + 1) * PAGE) : members;

		seen.forEach(place);

		const late = heading === "moving" ? members.filter((row) => row.late === true).length : 0;
		const inside = seen.map((row) => `wait-${row.todo}`);

		if (paged && page * PAGE + PAGE < members.length) {
			elements[`fold-${heading}-older`] = button("Show older", { name: "hum.older", args: { group: heading } });
			inside.push(`fold-${heading}-older`);
		}

		if (paged && page > 0) {
			elements[`fold-${heading}-newest`] = button("Show newest", { name: "hum.newest", args: { group: heading } });
			inside.push(`fold-${heading}-newest`);
		}

		elements[`fold-${heading}`] = { kind: "fold", heading: late > 0 ? `${heading}, ${late} late` : heading, count: members.length, children: inside };
		children.push(`fold-${heading}`);
	}

	elements.root = { kind: "stack", children };
	fit(elements);

	return { root: "root", elements };
};
