import type { Host } from "./host.ts";
import { typedEnd } from "./machine.ts";
import { accepted, kindAndVersion } from "./steps.ts";
import type { Library, Picked, Run } from "./saved.ts";

type Pick = { readonly type: string; readonly picked: Picked } | { readonly asks: string };

const COULD_NOT_TELL = "Hum could not tell. Which is it?";

const KIND_LINE = /^Kind:[ \t]*(.+?)[ \t]*$/im;

const ENDS = { merged: "done when its pull request merges", answer: "done when you have read the answer" } as const;

const endOf = (library: Library, name: string): keyof typeof ENDS => {
	const kind = library.kinds[name];

	return (kind === undefined ? undefined : typedEnd(kind)) ?? "merged";
};

export const typeNames = (library: Library): string[] => {
	const accepted = Object.keys(library.versions ?? {}).map((key) => key.slice(0, key.lastIndexOf("@")));

	return [...new Set([...accepted, ...Object.entries(library.kinds).filter(([, kind]) => typedEnd(kind) !== undefined).map(([name]) => name)])].filter((name) => library.kinds[name] !== undefined);
};

const said = (text: string, names: readonly string[]): { readonly type: string; readonly words: string } | undefined => {
	const lower = (value: string): string => value.toLowerCase();

	for (const name of names.toSorted((a, b) => b.length - a.length)) {
		const title = new RegExp(`^\\s*(${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})\\s*:`, "i").exec(text.split("\n")[0] ?? "");

		if (title?.[1] !== undefined) return { type: name, words: title[1] };
	}

	const line = KIND_LINE.exec(text)?.[1];
	const type = line === undefined ? undefined : names.find((name) => lower(name) === lower(line));

	return type === undefined || line === undefined ? undefined : { type, words: line };
};

const pickType = async (host: Host, library: Library, todo: { readonly title: string; readonly body: string }, parent?: { readonly type: string; readonly title: string }): Promise<Pick> => {
	const names = typeNames(library);
	const named = said(`${todo.title}\n${todo.body}`, names);

	if (named !== undefined) return { type: named.type, picked: { by: "you", why: `You said “${named.words.toLowerCase()}”, so Hum did not choose.` } };

	if (parent !== undefined && names.includes(parent.type)) return { type: parent.type, picked: { by: "part", why: `Part of ${parent.title}` } };

	if (host.choose === undefined) return { asks: COULD_NOT_TELL };

	const done = names.map((name) => `${name}: ${ENDS[endOf(library, name)]}`).join("\n");

	try {
		const answer = await host.choose({ question: `Which type of work is this Todo? Each is done when:\n${done}`, choices: names, items: [{ text: `# ${todo.title}\n${todo.body}` }] });
		const first = answer.answers[0];
		const type = answer.status === "answered" ? names.find((name) => name === first?.choice) : undefined;

		if (type === undefined) return { asks: first?.reason ?? COULD_NOT_TELL };

		return { type, picked: { by: "hum", why: first?.reason ?? "" } };
	} catch {
		return { asks: COULD_NOT_TELL };
	}
};

type Seat = {
	readonly host: Host;
	readonly library: Library;
	readonly chosen: Map<number, Run["kind"]>;
	readonly kindAsked: Set<number>;
	readonly queue: number[];
	readonly settle: () => Promise<void>;
	readonly holders: readonly ReadonlyMap<number, Run>[];
	readonly nameOf: (kind: Run["kind"]) => string;
	readonly ask: (id: number, run: undefined, text: string, choices: readonly string[]) => Promise<void>;
};

export const createPicking = ({ host, library, chosen, kindAsked, queue, settle, holders, nameOf, ask }: Seat) => {
	const picks = new Map<number, Picked>();

	const chose = (id: number, kind: Run["kind"], picked: Picked = { by: "you", why: "You chose it." }): void => {
		chosen.set(id, kind);

		if (accepted(library)) picks.set(id, picked);
	};

	const picking = async (id: number): Promise<boolean> => {
		if (!accepted(library) || chosen.has(id)) return false;

		const owner = holders.flatMap((held) => [...held]).find(([, run]) => run.parts?.some((part) => part.id === id) === true);
		const parent = owner === undefined ? undefined : { type: kindAndVersion(nameOf(owner[1].kind)).kind, title: (await host.todo(owner[0])).title };
		const made = await pickType(host, library, await host.todo(id), parent);

		if ("asks" in made) {
			kindAsked.add(id);
			await ask(id, undefined, made.asks, typeNames(library));

			return true;
		}

		const kind = library.kinds[made.type];

		if (kind !== undefined) chose(id, kind, made.picked);

		return false;
	};

	const picked = (id: number): { readonly pick?: Picked } => {
		const pick = picks.get(id);

		picks.delete(id);

		return pick === undefined ? {} : { pick };
	};

	const kindAnswered = async (id: number, said: string, text: string | undefined): Promise<void> => {
		if (!kindAsked.has(id)) return;

		const names = accepted(library) ? typeNames(library) : Object.keys(library.kinds);
		const kind = library.kinds[said] ?? Object.entries(library.kinds).find(([name]) => said.split(/\W+/).includes(name))?.[1];

		if (kind === undefined) return ask(id, undefined, text ?? "Which kind of work is this?", names);

		kindAsked.delete(id);
		chose(id, kind);
		queue.push(id);

		return settle();
	};

	return { picking, picked, chose, kindAnswered };
};
