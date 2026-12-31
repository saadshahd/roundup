import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { PathStep } from "../../../packages/contracts/generated/extension_board/PathStep";
import { added, canBeOptional, canMove, changed, type Field, isEnd, moved, refusal, removed, set, tick } from "./editor.ts";
import type { Line } from "./learn.ts";
import type { Example } from "./types.ts";
import { MAX_FIXES, MAX_PARTS, type Refusal, type Step, type Type } from "./type.ts";

export type Offer = { readonly id: string; readonly label: string; readonly models: readonly { readonly id: string; readonly label: string }[] };

export type EditorHost = {
	readonly types: () => Promise<readonly Type[]>;
	readonly offers: () => Promise<readonly Offer[]>;
	readonly inFlight: (name: string) => Promise<readonly string[]>;
	readonly own: () => Promise<readonly string[]>;
	readonly save: (type: Type, examples?: readonly Example[]) => Promise<void>;
	readonly undo: (name: string) => Promise<boolean>;
	readonly fit?: () => Promise<Line | undefined>;
};

type Args = { readonly type?: string; readonly value?: string; readonly step?: string };

export type Drawn = { readonly left: string[]; readonly right: string[] };

type Put = (id: string, element: Element) => string;

const UNSET = "(unset)";

const SELECTS: readonly Field[] = ["fails"];

const FIELDS: readonly Field[] = ["name", "who", "prompt", "optional", "fails"];

const RUN = "run";

const DEFAULT_RUN = "Claude Code · Sonnet";

export const doneWhen = (type: Type): string => (type.end === "answer" ? "Done when: you have the answer" : type.steps.some((step) => step.id === "draft") ? "Done when: the draft you approved is merged" : "Done when: its PR is reviewed and merged");

const FAILS = (step: Step, earlier: readonly Step[]): string => (step.fails === undefined ? "Stops the Todo" : step.fails === "you" ? "you" : `back to ${earlier.find((one) => one.id === step.fails)?.name || step.fails}, after ${MAX_FIXES} fixes to you`);

const ADDED = /^step-\d+$/;

const NOT_AVAILABLE = "not available";

const button = (label: string, name: string, args: Args = {}, main = false): Element => (main ? { kind: "button", label, action: { name, args }, main } : { kind: "button", label, action: { name, args } });

export const createEditor = (host: EditorHost) => {
	const drafts = new Map<string, Type>();
	const refused = new Map<string, Refusal>();
	const saved = new Map<string, { readonly flying: readonly string[]; readonly undoable: boolean }>();
	let chosen: string | undefined;

	const stored = async (name: string): Promise<Type | undefined> => (await host.types()).find((type) => type.name === name);

	const current = async (name: string): Promise<Type | undefined> => drafts.get(name) ?? (await stored(name));

	const absorb = async (inputs: Readonly<Record<string, string>> | undefined): Promise<void> => {
		const name = chosen;
		let type = name === undefined ? undefined : await current(name);

		if (name === undefined || type === undefined || inputs === undefined) return;

		const before = type;

		for (const step of before.steps) {
			const ticked = inputs[`${step.id}.tick`];

			if (ticked !== undefined && (ticked === "true") !== (step.optional !== undefined)) type = tick(type, step.id, ticked === "true");

			const run = inputs[`${step.id}.${RUN}`];

			if (run !== undefined) {
				const [engine = "", model = ""] = run === UNSET ? [] : run.split("|");
				const now = type.steps.find((one) => one.id === step.id);

				if (now !== undefined && ((now.engine ?? "") !== engine || (now.model ?? "") !== model)) type = set(set(type, step.id, "engine", engine), step.id, "model", model);
			}

			for (const field of FIELDS) {
				const sent = inputs[`${step.id}.${field}`];
				const value = sent === UNSET && SELECTS.includes(field) ? "" : sent;
				const now = type.steps.find((one) => one.id === step.id);

				if (value !== undefined && now !== undefined && (now[field] ?? "") !== value && !(field === "optional" && now.optional === undefined)) type = set(type, step.id, field, value);
			}
		}

		if (type !== before) drafts.set(name, type);
	};

	const where = (step: Step): string => {
		if (step.same !== undefined) return `Same step as in ${step.same.type}`;

		if (ADDED.test(step.id)) return "Added by you";

		return step.source ?? "Part of the type";
	};

	const stepOf = (type: Type, step: Step, offers: readonly Offer[], put: Put, fault: Refusal | undefined, after: boolean): PathStep => {
		const key = (name: string): string => `${step.id}-${name}`;
		const children: string[] = [];
		const add = (name: string, element: Element): void => void children.push(put(key(name), element));
		const at = type.steps.findIndex((one) => one.id === step.id);
		const fails = fault?.step === step.id;
		const own = ADDED.test(step.id) ? "added" : step.optional === undefined ? "next" : "optional";
		const mark = fails ? "at-fault" : own;

		if (step.id === "ask") return { mark, name: step.name, at: { kind: "you" } };

		const bar: string[] = [];

		add("from", { kind: "text", text: where(step), quiet: true });

		if (canMove(step) || (!isEnd(step) && step.id !== "ask")) {
			if (at > 1) bar.push(put(key("up"), { kind: "button", label: "↑", action: { name: "hum.move-up", args: { step: step.id } } }));

			if (at < type.steps.length - 1) bar.push(put(key("down"), { kind: "button", label: "↓", action: { name: "hum.move-down", args: { step: step.id } } }));
		}

		if (!isEnd(step)) bar.push(put(key("remove"), button("Remove", "hum.remove-step", { step: step.id })));

		if (bar.length > 0) add("bar", { kind: "action-bar", default: "", children: bar });

		if (ADDED.test(step.id)) {
			add("name", { kind: "input", label: "Name", name: `${step.id}.name`, value: step.name, action: { name: "hum.edit", args: {} } });
			add("who-label", { kind: "text", text: "Who" });
			add("who", { kind: "segments", label: "Who", value: `${step.id}-who-${step.who}`, segments: (["Agent", "You"] as const).map((who) => ({ id: `${step.id}-who-${who}`, label: who, action: { name: "hum.set-who", args: { step: step.id, value: who } } })) });
		}

		const engines = offers.some((offer) => offer.id === step.engine) || step.engine === undefined ? offers : [...offers, { id: step.engine, label: `${step.engine} (${NOT_AVAILABLE})`, models: [] }];
		const modelLabel = (offer: Offer, model: string | undefined): string | undefined => (model === undefined ? undefined : offer.models.find((one) => one.id === model)?.label ?? `${model} (${NOT_AVAILABLE})`);

		const runLine = ((): string | undefined => {
			const offer = engines.find((one) => one.id === step.engine);

			return offer === undefined ? undefined : [offer.label, modelLabel(offer, step.model)].filter((part) => part !== undefined).join(" · ");
		})();

		if (step.who === "Agent") {
			const options = engines.flatMap((offer) => [{ id: offer.id, label: offer.label }, ...offer.models.map((one) => ({ id: `${offer.id}|${one.id}`, label: `${offer.label} · ${one.label}` }))]);
			const lost = step.engine !== undefined && step.model !== undefined && !options.some((one) => one.id === `${step.engine}|${step.model}`);
			const value = step.engine === undefined ? UNSET : step.model === undefined ? step.engine : `${step.engine}|${step.model}`;

			add("run", { kind: "select", label: "Runs on", name: `${step.id}.${RUN}`, value, options: [{ id: UNSET, label: runLine ?? DEFAULT_RUN }, ...options, ...(lost ? [{ id: value, label: runLine ?? value }] : [])], action: { name: "hum.edit", args: {} } });
		}

		const earlier = type.steps.slice(0, at).filter((one) => one.id !== "ask");

		add("fails", { kind: "select", label: "If it fails", name: `${step.id}.fails`, value: step.fails ?? UNSET, options: [{ id: UNSET, label: "Stops the Todo" }, { id: "you", label: "It comes to you" }, ...earlier.map((one) => ({ id: one.id, label: `Back to ${one.name || one.id}, after ${MAX_FIXES} fixes to you` }))], action: { name: "hum.edit", args: {} } });

		if (canBeOptional(step, type.end) || step.id === "review") {
			add("optional", { kind: "text", text: "Optional" });
			add("tick", { kind: "toggle", label: step.optional === undefined ? "Runs every time" : "Hum skips it when", name: `${step.id}.tick`, on: step.optional !== undefined, action: { name: "hum.edit", args: {} } });

			if (step.optional !== undefined) {
				add("rule", { kind: "input", label: "Rule", name: `${step.id}.optional`, value: step.optional, action: { name: "hum.edit", args: {} } });

				if (step.optional === "") add("only", { kind: "text", text: "Only you skip it", quiet: true });
			}
		}

		if (step.who === "Agent") add("prompt", { kind: "text-area", label: "Prompt", name: `${step.id}.prompt`, value: step.prompt ?? "", action: { name: "hum.edit", args: {} } });

		const limits = [step.fails !== undefined && step.fails !== "you" ? `Fixes: up to ${MAX_FIXES} tries, then it comes to you` : undefined, step.id === "build" && type.end === "merged" ? `Parts: work too big for one PR is split, up to ${MAX_PARTS}` : undefined].filter((line) => line !== undefined);

		if (limits.length > 0) add("limits", { kind: "facts", rows: limits.map((line, index) => ({ label: index === 0 ? "Limits" : "", value: line })) });

		const note = [step.who === "Agent" ? runLine ?? (ADDED.test(step.id) ? DEFAULT_RUN : undefined) : undefined, step.optional === undefined ? undefined : step.optional === "" ? "Only you skip it" : `Skipped when ${step.optional}`, `If it fails: ${FAILS(step, earlier)}`].filter((line) => line !== undefined).join("\n");
		const drawn: PathStep = { mark, name: step.name === "" ? "New step" : step.name, id: step.id, children, show: "open", note, at: step.id !== "review" && step.who === "You" ? { kind: "you" } : { kind: "label", text: step.id === "review" ? "Reviewer" : step.id === "merge" ? "Hum" : step.who } };

		if (fails) drawn.keeps = own;

		if (after) drawn.open = false;

		return drawn;
	};

	const draw = async (put: Put): Promise<Drawn> => {
		const types = await host.types();
		const offers = await host.offers();
		const left: string[] = [];
		const right: string[] = [];

		if (chosen === undefined || !types.some((type) => type.name === chosen)) chosen = types[0]?.name;

		left.push(put("editor-head", { kind: "heading", text: `Hum runs ${types.length} types of work here` }));

		for (const type of types) {
			const unsaved = drafts.has(type.name) && changed(type, drafts.get(type.name) ?? type);

			left.push(put(`pick-${type.name}`, { kind: "button", label: type.name, action: { name: "hum.pick-type", args: { type: type.name } }, row: { note: doneWhen(type), side: unsaved ? "Not saved" : undefined, selected: type.name === chosen } }));
		}

		for (const own of await host.own()) {
			left.push(put(`own-${own}`, { kind: "text", text: own }));
			left.push(put(`own-${own}-note`, { kind: "text", text: `This type is in .hum/kinds/${own}.json. Edit it there.`, quiet: true }));
		}

		const fit = await host.fit?.();

		if (fit !== undefined) {
			left.push(put("fit", { kind: "text", text: fit.text }));

			if (fit.day !== undefined) left.push(put("fit-day", { kind: "text", text: `Looked ${fit.day}`, quiet: true }));

			left.push(put("look-again", fit.open === true ? button("Look again", "hum.read-again") : button("Look again", "hum.look-again")));
		}

		left.push(put("again", button("Read this Project again", "hum.read-again")));

		const type = chosen === undefined ? undefined : await current(chosen);
		const base = types.find((one) => one.name === chosen);

		if (type === undefined || base === undefined) return { left, right };

		const dirty = changed(base, type);
		const fault = refused.get(type.name);
		const steps: PathStep[] = [];

		const after = saved.get(type.name);

		right.push(put("type-head", { kind: "heading", text: type.name }));
		right.push(put("type-done", { kind: "text", text: doneWhen(type) }));

		const bar = [put("save", { kind: "button", label: "Save", action: { name: "hum.save-type", args: {} }, main: true, off: !dirty })];

		if (dirty) bar.push(put("discard", button("Discard", "hum.discard")));

		if (!dirty && after?.undoable === true) bar.push(put("undo", button("Undo", "hum.undo-save")));

		right.push(put("save-bar", { kind: "action-bar", default: "save", children: bar }));

		if (fault !== undefined) right.push(put(`${fault.step}-fault`, { kind: "text", text: fault.line, error: true }));

		if (after !== undefined && after.flying.length > 0) right.push(put("flying", { kind: "text", text: `Saved for new Todos. In flight, still on the flow they started with: ${after.flying.join(", ")}`, quiet: true }));
		else if (after?.undoable === true) right.push(put("flying", { kind: "text", text: "Saved for new Todos.", quiet: true }));
		else if (fault === undefined) right.push(put("after", { kind: "text", text: "New Todos take what you save. Todos in flight keep the flow they started with.", quiet: true }));

		for (const step of type.steps) steps.push(stepOf(type, step, offers, put, fault, after !== undefined));

		right.push(put("type-path", { kind: "path", steps, joined: true }));
		right.push(put("add-step-bar", { kind: "action-bar", default: "", children: [put("add-step", button("Add a step", "hum.add-step"))] }));

		return { left, right };
	};

	const click = async (action: string, args: Args, inputs?: Readonly<Record<string, string>>): Promise<boolean> => {
		const known = ["hum.edit", "hum.pick-type", "hum.move-up", "hum.move-down", "hum.remove-step", "hum.add-step", "hum.set-who", "hum.save-type", "hum.discard", "hum.undo-save"];

		if (!known.includes(action)) return false;

		await absorb(inputs);

		const name = chosen;
		const type = name === undefined ? undefined : await current(name);

		if (action === "hum.pick-type") chosen = args.type;

		if (name === undefined || type === undefined) return true;

		const keep = (next: Type): void => void (drafts.set(name, next), saved.delete(name), refused.delete(name));
		const stepId = args.step ?? "";

		if (action === "hum.move-up") keep(moved(type, stepId, -1));
		else if (action === "hum.move-down") keep(moved(type, stepId, 1));
		else if (action === "hum.remove-step") keep(removed(type, stepId));
		else if (action === "hum.add-step") keep(added(type, args.value === "You" ? "You" : "Agent"));
		else if (action === "hum.set-who") keep(set(type, stepId, "who", args.value ?? "Agent"));
		else if (action === "hum.discard") {
			drafts.delete(name);
			refused.delete(name);
		}
		else if (action === "hum.save-type") {
			const line = refusal(type);

			if (line !== undefined) refused.set(name, line);
			else {
				const flying = await host.inFlight(name);

				await host.save(type);
				drafts.delete(name);
				refused.delete(name);
				saved.set(name, { flying, undoable: true });
			}
		} else if (action === "hum.undo-save") {
			await host.undo(name);
			drafts.delete(name);
			saved.set(name, { flying: [], undoable: false });
		}

		return true;
	};

	return { draw, click, dirty: (): boolean => drafts.size > 0 };
};
