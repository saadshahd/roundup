import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import { RULES } from "./audit/steps.ts";
import type { Progress } from "./audit/read.ts";
import type { Audit, Found } from "./audit/types.ts";
import { createEditor, type EditorHost } from "./editor-page.ts";
import type { Learn, Proposal } from "./learn.ts";
import { checkType, MAX_PARTS, type Step, type Type } from "./type.ts";

type Look = "never" | "asked" | "always";

type Done = "merged" | "filed";

type Choice = { readonly look?: Look; readonly done?: Done };

type View =
	| { readonly kind: "start"; readonly failed?: string }
	| { readonly kind: "reading"; readonly seen: Progress }
	| { readonly kind: "found"; readonly audit: Audit; readonly anyway: boolean }
	| { readonly kind: "accepted"; readonly once: boolean }
	| { readonly kind: "editing" }
	| { readonly kind: "proposal"; readonly proposal: Proposal; readonly done?: "added" | "left" };

export type Watch = { readonly progress: (seen: Progress) => void; readonly halted: () => boolean };

export type PageHost = EditorHost & {
	readonly allowed: boolean;
	readonly sorter: () => Promise<string | undefined>;
	readonly read: (watch: Watch) => Promise<Audit>;
	readonly keep: (found: Audit) => Promise<void>;
	readonly kept: () => Promise<Audit | undefined>;
	readonly hadTodo: () => Promise<boolean>;
	readonly runsOn: () => Promise<string | undefined>;
	readonly show: (panel: Panel) => Promise<void>;
	readonly learn?: Learn;
};

type Args = { readonly type?: string; readonly value?: string; readonly step?: string };

type Click = { readonly action: string; readonly args: Args; readonly inputs?: Readonly<Record<string, string>> };

const LOOKS = [["never", "Never"], ["asked", "When asked"], ["always", "Always"]] as const satisfies readonly (readonly [Look, string])[];

const DONES = [["merged", "When its PR is merged"], ["filed", "When the Issue is filed"]] as const satisfies readonly (readonly [Done, string])[];

const LOOK_ID = "look-app";

const WORDS = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine"];

const number = (n: number): string => n.toLocaleString("en-US");

const percent = (part: number, whole: number): number => Math.round((part * 100) / whole);

const lookOf = (type: Type): Look => {
	const step = type.steps.find((one) => one.id === LOOK_ID);

	return step === undefined ? "never" : step.optional === undefined ? "always" : "asked";
};

const doneOf = (type: Type): Done => type.steps.find((one) => one.id === "issue")?.issue ?? "merged";

const withChoice = (found: Found, choice: Choice): Type => {
	let steps: Step[] = [...found.type.steps];
	const had = steps.find((one) => one.id === LOOK_ID);

	if (choice.look === "never") steps = steps.filter((one) => one.id !== LOOK_ID);
	else if (choice.look !== undefined) {
		const { optional, ...rest } = had ?? { id: LOOK_ID, name: "Look at it in the App", does: "Look at it in the App", who: "You" as const, fails: "build" };
		const look: Step = choice.look === "asked" ? { ...rest, optional: RULES.look } : rest;

		if (had === undefined) steps.splice(Math.max(0, steps.findIndex((one) => one.id === "merge")), 0, look);
		else steps = steps.map((one) => (one.id === LOOK_ID ? look : one));
	}

	if (choice.done !== undefined) steps = steps.map((one) => (one.id === "issue" ? { ...one, issue: choice.done } : one));

	return { ...found.type, steps };
};

const button = (label: string, name: string, args: Args = {}, main = false): Element => (main ? { kind: "button", label, action: { name, args }, main } : { kind: "button", label, action: { name, args } });

const pathOf = (type: Type): PathStep[] =>
	type.steps.map((step) => {
		const notes = [step.id === "build" && type.end === "merged" ? `Work too big for one PR is split, up to ${MAX_PARTS} parts` : undefined, step.source, step.optional === undefined ? undefined : `Hum skips it when ${step.optional}`].filter((note) => note !== undefined);

		return notes.length === 0 ? { mark: step.optional === undefined ? "next" : "optional", name: step.name } : { mark: step.optional === undefined ? "next" : "optional", name: step.name, note: notes.join(". ") };
	});

const pathWith = (type: Type, proposal: Proposal): PathStep[] => {
	const plain = pathOf(type);
	const later = proposal.order.slice(proposal.order.indexOf(proposal.step.id) + 1);
	const before = type.steps.findIndex((one) => later.includes(one.id));
	const at = before >= 0 ? before : plain.length - 1;

	plain.splice(at, 0, { mark: "added", name: proposal.step.name });

	return plain;
};

const doneLine = (found: Found): string => {
	if (found.type.end === "answer") return "Done when: you have read the answer.";

	const base = "Done when: its PR is reviewed and merged.";

	return found.withPr === undefined || found.merged === undefined || found.landed === undefined || found.withPr === 0 ? base : `${base} Of the ${number(found.withPr)} with a PR, ${percent(found.merged, found.withPr)}% merged;${found.merged === 0 ? " none" : ` ${percent(found.landed, found.merged)}% of those`} had passed review.`;
};

export const createPage = (host: PageHost) => {
	let view: View | undefined;
	let list: Panel | undefined;
	let token = 0;
	let readFrom: View | undefined;
	const editor = createEditor({ ...host, fit: host.learn?.line });
	let pending: Promise<void> = Promise.resolve();
	const left = new Set<string>();
	const picks = new Map<string, Choice>();

	const choiceOf = (name: string): Choice => picks.get(name) ?? {};

	const pick = (name: string, over: Choice): void => void picks.set(name, { ...choiceOf(name), ...over });

	const build = (): Panel => ({ root: "root", elements: {} });

	const drawn = async (current: View): Promise<Panel> => {
		const panel = build();
		const { elements } = panel;
		const children: string[] = [];
		const put = (id: string, element: Element): void => void ((elements[id] = element), children.push(id));
		const had = await host.hadTodo();

		const back = (): void => {
			if (had) put("back", button("Back to the list", "hum.close"));
		};

		const give = (): void => {
			put("add", { kind: "input", label: "Give Hum a Todo", name: "title" });
			put("add-go", button("Add", "hum.add"));
		};

		if (current.kind === "start") {
			put("head", { kind: "heading", text: "Hum does not know your work yet" });

			if (current.failed !== undefined) put("failed", { kind: "text", text: `Hum could not finish reading: ${current.failed}`, error: true });

			if (!host.allowed) put("denied", { kind: "text", text: "Allow Hum to read past sessions in its settings first." });
			else {
				const sorter = await host.sorter();

				if (sorter === "agy") put("agy", { kind: "text", text: "Sorting with agy can use up to 450,000 tokens, most of them from its cache.", quiet: true });

				put("read", button("Read this Project", "hum.read", {}, true));
			}

			give();
			back();
		} else if (current.kind === "reading") {
			const { done, total, prs, issues } = current.seen;

			put("head", { kind: "heading", text: "Reading how you work" });
			put("bar", { kind: "progress", done, total, label: `${number(done)} of ${number(total)} sessions read` });
			put("counts", { kind: "facts", rows: [{ label: "Sessions", value: number(done) }, { label: "PRs", value: number(prs) }, { label: "Issues", value: number(issues) }] });
			put("stop", button("Stop", "hum.stop-read", {}));
		} else if (current.kind === "found") {
			const { audit } = current;
			const cannotReach = !audit.github && !current.anyway && !audit.tooLittle;
			const kept = audit.types.filter((one) => !left.has(one.type.name));
			const inTypes = audit.types.reduce((sum, one) => sum + one.asks, 0);

			if (cannotReach) {
				put("head", { kind: "heading", text: "Hum could not reach GitHub" });
				put("lede", { kind: "text", text: "These types are built from your sessions alone, so they cannot say how often a change lands." });
			} else if (audit.tooLittle) {
				put("head", { kind: "heading", text: "There is too little history to tell your types yet" });
				put("lede", { kind: "text", text: "Hum can start with Change and learn the rest as you work." });
			} else {
				put("head", { kind: "heading", text: `${WORDS[audit.types.length] ?? audit.types.length} ${audit.types.length === 1 ? "type covers" : "types cover"} ${percent(inTypes, audit.placed)}% of what you ask for` });
				put("lede", { kind: "text", text: `Found in ${number(audit.placed)} asks. Tried on ${number(audit.held.tried)} others, they fit ${number(audit.held.fit)}.` });
			}

			for (const found of audit.types) {
				const name = found.type.name;
				const id = `type-${name}`;
				const row: string[] = [];
				const add = (key: string, element: Element): void => void ((elements[`${id}-${key}`] = element), row.push(`${id}-${key}`));

				if (left.has(name)) add("back", button("Put it back", "hum.put-back", { type: name }));
				else {
					const choice = choiceOf(name);
					const edited = withChoice(found, choice);

					add("done", { kind: "text", text: cannotReach || audit.tooLittle ? doneLine({ ...found, withPr: undefined }) : doneLine(found) });
					add("path", { kind: "path", steps: pathOf(edited), joined: true });

					if (found.type.end === "merged") {
						add("look", { kind: "segments", label: "Look at it in the App", value: `look-${name}-${lookOf(edited)}`, segments: LOOKS.map(([value, label]) => ({ id: `look-${name}-${value}`, label, action: { name: "hum.look", args: { type: name, value } } })) });
					}

					if (found.type.steps.some((one) => one.id === "issue")) {
						add("done-when", { kind: "segments", label: `You asked for an Issue ${found.issues} times. When is that Todo done?`, value: `done-${name}-${doneOf(edited)}`, segments: DONES.map(([value, label]) => ({ id: `done-${name}-${value}`, label, action: { name: "hum.done", args: { type: name, value } } })) });
					}

					if (found.examples.length > 0) {
						add("from", { kind: "text", text: "From your history", quiet: true });
						found.examples.forEach((example, index) => add(`example-${index}`, { kind: "text", text: example.pr === undefined ? example.title : `${example.title} (#${example.pr})` }));
					}

					if (audit.types.length > 1) add("leave", button("Leave this type out", "hum.leave-out", { type: name }));
				}

				elements[id] = { kind: "wait-row", title: name, count: found.asks, tone: left.has(name) ? "quiet" : "neutral", children: row };
				children.push(id);
			}

			if (!audit.tooLittle && audit.fitNone > 0) put("none", { kind: "text", text: `${number(audit.fitNone)} asks fit none of these.`, quiet: true });

			for (const { engine, count } of audit.unreadable) put(`unreadable-${engine}`, { kind: "text", text: `${number(count)} ${engine} ${count === 1 ? "session" : "sessions"} could not be read.`, quiet: true });

			if (cannotReach) {
				put("retry", button("Try GitHub again", "hum.read"));
				put("anyway", button("Use them anyway", "hum.use-anyway", {}, true));
			} else if (audit.tooLittle) put("accept", button("Use Change", "hum.accept", {}, true));
			else if (kept.length === 0) put("accept", { kind: "button", label: "Use these 0 types", action: { name: "hum.accept", args: {} }, off: true });
			else put("accept", button(`Use these ${kept.length} types`, "hum.accept", {}, true));

			back();
		} else if (current.kind === "proposal") {
			const { proposal, done } = current;
			const path = (await host.types()).find((type) => type.name === proposal.type);

			put("head", { kind: "heading", text: `Add a step to ${proposal.type}?` });

			if (done === "added") {
				put("did", { kind: "text", text: `${proposal.type} now has the step` });
				put("did-note", { kind: "text", text: "New Todos take it from today.", quiet: true });
				put("undo", button("Undo", "hum.undo-proposal"));
			} else if (done === "left") {
				put("did", { kind: "text", text: `${proposal.type} stays as it was` });
				put("did-note", { kind: "text", text: "Hum will not propose this step again.", quiet: true });
				put("undo", button("Undo", "hum.undo-proposal"));
			} else {
				put("why", { kind: "text", text: `${proposal.count} of ${proposal.of} ${proposal.type} Todos held the step “${proposal.step.name}”, which ${proposal.type} does not list.` });

				for (const one of proposal.cases) elements[`case-${one.key}`] = { kind: "wait-row", title: one.title, tone: "quiet", children: [] };

				put("cases", { kind: "fold", heading: `The ${proposal.cases.length} cases`, count: proposal.cases.length, children: proposal.cases.map((one) => `case-${one.key}`) });
				put("flying", { kind: "text", text: proposal.flying.length === 0 ? "No Todos are in flight." : `In flight, finishing on the path they started: ${proposal.flying.join(", ")}`, quiet: true });

				if (path !== undefined) put("path", { kind: "path", steps: pathWith(path, proposal), joined: true });

				put("add-step", button("Add the step", "hum.add-proposal", {}, true));
				put("leave-step", button("Leave it out", "hum.leave-proposal"));
				put("look-again", button("Look again", "hum.look-again"));
			}

			put("back-list", button("Back to the list", "hum.close"));
		} else if (current.kind === "editing") {
			const { left: at, right } = await editor.draw((id, element) => ((elements[id] = element), id));

			elements.editor = { kind: "split", left: at, right };
			children.splice(0, children.length, "editor");
			back();
		} else {
			const types = await host.types();

			put("head", { kind: "heading", text: `Hum runs ${types.length} ${types.length === 1 ? "type" : "types"} of work here` });
			give();

			for (const type of types) {
				const id = `type-${type.name}`;
				const row: string[] = [];

				if (type.end === "merged") {
					elements[`${id}-look`] = { kind: "text", text: `Look at it in the App: ${LOOKS.find(([value]) => value === lookOf(type))?.[1] ?? ""}` };
					row.push(`${id}-look`);
				}

				elements[`${id}-path`] = { kind: "path", steps: pathOf(type), joined: true };
				row.push(`${id}-path`);
				elements[id] = { kind: "wait-row", title: type.name, tone: "neutral", children: row };
				children.push(id);
			}

			put("change", button("Change these", "hum.change-these"));

			if (!current.once) back();
		}

		elements.root = { kind: "stack", children };

		return panel;
	};

	const accepted = async (): Promise<boolean> => (await host.types()).length > 0;

	const over = async (drawing: Panel): Promise<Panel> => {
		list = drawing;

		if ((await host.runsOn()) === "GitHub CI") return drawing;

		const proposed = view === undefined ? await host.learn?.proposal() : undefined;
		const opened = view ?? ((await host.hadTodo()) || (await accepted()) ? undefined : ({ kind: "start" } as const));

		if (opened !== undefined) return drawn(opened);

		const root = drawing.elements[drawing.root];

		if (root?.kind !== "stack") return drawing;

		const extra = { "types-of-work": { kind: "button" as const, label: "Types of work", action: { name: "hum.types-of-work", args: {} }, row: {} }, proposal: button(`Add a step to ${proposed?.type}?`, "hum.open-proposal") };
		const kept = proposed === undefined ? drawing.elements : { ...drawing.elements, proposal: extra.proposal };

		return { root: drawing.root, elements: { ...kept, "types-of-work": extra["types-of-work"], [drawing.root]: { ...root, children: [...root.children, ...(proposed === undefined ? [] : ["proposal"]), "types-of-work"] } } };
	};

	const draw = async (): Promise<void> => {
		await host.show(await over(list ?? { root: "root", elements: { root: { kind: "stack", children: [] } } }));
	};

	const read = async (): Promise<void> => {
		const mine = ++token;
		const stale = (): boolean => mine !== token;

		readFrom = view?.kind === "editing" ? view : undefined;
		view = { kind: "reading", seen: { done: 0, total: 0, prs: 0, issues: 0 } };
		await draw();

		try {
			const found = await host.read({
				progress: (seen) => {
					if (!stale()) {
						view = { kind: "reading", seen };
						void draw();
					}
				},
				halted: stale,
			});

			if (stale()) return;

			await host.keep(found);
			left.clear();
			picks.clear();
			view = { kind: "found", audit: found, anyway: false };
		} catch (error) {
			if (stale()) return;

			view = { kind: "start", failed: error instanceof Error ? error.message : "reading failed" };
		}

		await draw();
	};

	const accept = async (): Promise<void> => {
		if (view?.kind !== "found") return;

		const { audit } = view;
		const chosen = audit.types.filter((one) => !left.has(one.type.name)).map((one) => ({ one, type: withChoice(one, choiceOf(one.type.name)) }));

		for (const { type } of chosen) {
			const refused = checkType(type);

			if (refused !== undefined) {
				view = { kind: "start", failed: refused.line };

				return;
			}
		}

		const had = await host.types();
		const edited = (name: string): boolean => had.some((one) => one.name === name && one.steps.some((step) => step.edited === true));

		for (const { one, type } of chosen) if (!edited(type.name)) await host.save(type, one.examples);

		view = { kind: "accepted", once: true };
	};

	const named = (args: Args): string => args.type ?? "";

	const looked = (value: string | undefined): Look | undefined => LOOKS.find(([one]) => one === value)?.[0];

	const doned = (value: string | undefined): Done | undefined => DONES.find(([one]) => one === value)?.[0];

	const click = async ({ action, args, inputs }: Click): Promise<boolean> => {
		if (view?.kind === "editing" && (await editor.click(action, args, inputs))) {
			await draw();

			return true;
		}

		if (action === "hum.read" || action === "hum.read-again") {
			pending = read();

			return true;
		} else if (action === "hum.stop-read") {
			token++;
			view = readFrom ?? { kind: "start" };
			readFrom = undefined;
		} else if (action === "hum.use-anyway" && view?.kind === "found") view = { ...view, anyway: true };
		else if (action === "hum.leave-out") left.add(named(args));
		else if (action === "hum.put-back" && args.type !== undefined) left.delete(named(args));
		else if (action === "hum.look") pick(named(args), { look: looked(args.value) });
		else if (action === "hum.done") pick(named(args), { done: doned(args.value) });
		else if (action === "hum.accept") await accept();
		else if (action === "hum.open-proposal") {
			const proposal = await host.learn?.proposal();

			if (proposal !== undefined) view = { kind: "proposal", proposal };
		} else if (action === "hum.add-proposal" && view?.kind === "proposal") {
			await host.learn?.add(view.proposal);
			view = { kind: "proposal", proposal: view.proposal, done: "added" };
		} else if (action === "hum.leave-proposal" && view?.kind === "proposal") {
			await host.learn?.leave(view.proposal);
			view = { kind: "proposal", proposal: view.proposal, done: "left" };
		} else if (action === "hum.undo-proposal" && view?.kind === "proposal") {
			if (view.done === "added") await host.learn?.undoAdd(view.proposal);
			else await host.learn?.unleave(view.proposal);

			view = { kind: "proposal", proposal: view.proposal };
		} else if (action === "hum.look-again") {
			await host.learn?.again();

			const next = await host.learn?.proposal();

			view = next === undefined ? (view?.kind === "proposal" ? undefined : view) : { kind: "proposal", proposal: next };
		} else if (action === "hum.close") view = undefined;
		else if (action === "hum.types-of-work") view = (await accepted()) ? { kind: "editing" } : { kind: "start" };
		else if (action === "hum.change-these") view = { kind: "editing" };
		else if (action === "hum.close-editor") view = { kind: "accepted", once: false };
		else return false;

		await draw();

		return true;
	};

	return {
		over,
		draw,
		click,
		idle: (): Promise<void> => pending,
		given: (): void => {
			if (view?.kind === "accepted" && view.once) view = undefined;
		},
	};
};
