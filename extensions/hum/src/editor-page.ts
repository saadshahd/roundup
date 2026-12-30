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

const SELECTS: readonly Field[] = ["engine", "model", "fails"];

const FIELDS: readonly Field[] = ["name", "who", "prompt", "engine", "model", "optional", "fails"];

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

	const stepOf = (type: Type, step: Step, offers: readonly Offer[], put: Put, fault: Refusal | undefined): PathStep => {
		const key = (name: string): string => `${step.id}-${name}`;
		const children: string[] = [];
		const add = (name: string, element: Element): void => void children.push(put(key(name), element));
		const at = type.steps.findIndex((one) => one.id === step.id);
		const mark = step.optional === undefined ? "next" : "optional";

		if (step.id === "ask") return { mark, name: step.name };

		if (canMove(step) || (!isEnd(step) && step.id !== "ask")) {
			if (at > 1) add("up", button("Move up", "hum.move-up", { step: step.id }));

			if (at < type.steps.length - 1) add("down", button("Move down", "hum.move-down", { step: step.id }));
		}

		if (!isEnd(step)) add("remove", button("Remove", "hum.remove-step", { step: step.id }));

		add("from", { kind: "text", text: where(step), quiet: true });

		if (ADDED.test(step.id)) {
			add("name", { kind: "input", label: "Name", name: `${step.id}.name`, value: step.name, action: { name: "hum.edit", args: {} } });
			add("who", { kind: "select", label: "Who", name: `${step.id}.who`, value: step.who, options: [{ id: "Agent", label: "Agent" }, { id: "You", label: "You" }], action: { name: "hum.edit", args: {} } });
		}

		if (step.who === "Agent") {
			const engines = offers.some((offer) => offer.id === step.engine) || step.engine === undefined ? offers : [...offers, { id: step.engine, label: `${step.engine} (${NOT_AVAILABLE})`, models: [] }];
			const models = engines.find((offer) => offer.id === step.engine)?.models ?? [];
			const lost = step.model !== undefined && !models.some((one) => one.id === step.model);

			add("engine", { kind: "select", label: "Runs on", name: `${step.id}.engine`, value: step.engine ?? UNSET, options: [{ id: UNSET, label: "Default" }, ...engines.map((offer) => ({ id: offer.id, label: offer.label }))], action: { name: "hum.edit", args: {} } });
			add("model", { kind: "select", label: "Model", name: `${step.id}.model`, value: step.model ?? UNSET, options: [{ id: UNSET, label: "Default" }, ...models.map((one) => ({ id: one.id, label: one.label })), ...(lost && step.model !== undefined ? [{ id: step.model, label: `${step.model} (${NOT_AVAILABLE})` }] : [])], action: { name: "hum.edit", args: {} } });
			add("prompt", { kind: "text-area", label: "Prompt", name: `${step.id}.prompt`, value: step.prompt ?? "", action: { name: "hum.edit", args: {} } });
		}

		const earlier = type.steps.slice(0, at).filter((one) => one.id !== "ask");

		add("fails", { kind: "select", label: "If it fails", name: `${step.id}.fails`, value: step.fails ?? UNSET, options: [{ id: UNSET, label: "Stops the Todo" }, { id: "you", label: "Comes to you" }, ...earlier.map((one) => ({ id: one.id, label: `Back to ${one.name || one.id}` }))], action: { name: "hum.edit", args: {} } });

		if (canBeOptional(step, type.end) || step.id === "review") {
			add("tick", { kind: "toggle", label: step.optional === undefined ? "Runs every time" : "Hum skips it when", name: `${step.id}.tick`, on: step.optional !== undefined, action: { name: "hum.edit", args: {} } });

			if (step.optional !== undefined) {
				add("rule", { kind: "input", label: "Rule", name: `${step.id}.optional`, value: step.optional, action: { name: "hum.edit", args: {} } });

				if (step.optional === "") add("only", { kind: "text", text: "Only you skip it", quiet: true });
			}
		}

		const limits = [step.fails !== undefined && step.fails !== "you" ? `Fixes: up to ${MAX_FIXES} tries, then it comes to you` : undefined, step.id === "build" && type.end === "merged" ? `Parts: work too big for one PR is split, up to ${MAX_PARTS}` : undefined].filter((line) => line !== undefined);

		if (limits.length > 0) add("limits", { kind: "facts", rows: limits.map((line, index) => ({ label: index === 0 ? "Limits" : "", value: line })) });

		if (fault?.step === step.id) add("fault", { kind: "text", text: fault.line, error: true });

		const drawn: PathStep = { mark, name: step.name === "" ? "New step" : step.name, id: step.id, children, show: "open" };

		if (fault?.step === step.id) drawn.open = true;

		return drawn;
	};

	const draw = async (put: Put): Promise<Drawn> => {
		const types = await host.types();
		const offers = await host.offers();
		const left: string[] = [];
		const right: string[] = [];

		if (chosen === undefined || !types.some((type) => type.name === chosen)) chosen = types[0]?.name;

		left.push(put("editor-head", { kind: "heading", text: "Types of work" }));

		for (const type of types) {
			const mark = drafts.has(type.name) && changed(type, drafts.get(type.name) ?? type) ? " (not saved)" : "";

			left.push(put(`pick-${type.name}`, button(`${type.name}${mark}`, "hum.pick-type", { type: type.name }, type.name === chosen)));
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

		right.push(put("type-head", { kind: "heading", text: type.name }));

		for (const step of type.steps) steps.push(stepOf(type, step, offers, put, fault));

		right.push(put("type-path", { kind: "path", steps }));
		right.push(put("add-agent", button("Add a step for an Agent", "hum.add-step", { value: "Agent" })));
		right.push(put("add-you", button("Add a step for You", "hum.add-step", { value: "You" })));

		if (dirty) right.push(put("unsaved", { kind: "text", text: "Not saved" }));

		right.push(put("save", { kind: "button", label: "Save", action: { name: "hum.save-type", args: {} }, main: true, off: !dirty }));
		right.push(put("discard", { kind: "button", label: "Discard", action: { name: "hum.discard", args: {} }, off: !dirty }));

		const after = saved.get(type.name);

		if (after !== undefined) {
			right.push(put("after", { kind: "text", text: "New Todos take what you save. Todos in flight keep the flow they started with.", quiet: true }));

			if (after.flying.length > 0) right.push(put("flying", { kind: "text", text: `In flight: ${after.flying.join(", ")}`, quiet: true }));

			if (after.undoable) right.push(put("undo", button("Undo", "hum.undo-save")));
		}

		return { left, right };
	};

	const click = async (action: string, args: Args, inputs?: Readonly<Record<string, string>>): Promise<boolean> => {
		const known = ["hum.edit", "hum.pick-type", "hum.move-up", "hum.move-down", "hum.remove-step", "hum.add-step", "hum.save-type", "hum.discard", "hum.undo-save"];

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
