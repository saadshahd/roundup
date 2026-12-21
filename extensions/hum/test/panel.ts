import type { Element } from "../../../packages/contracts/generated/extension/Element";
import type { Row, Wait } from "../src/panel.ts";
import type { Panel } from "../../../packages/contracts/generated/extension/Panel";

export const childrenOf = (panel: Panel | undefined): string[] => {
	const root = panel?.elements[panel.root];

	return root?.kind === "stack" ? root.children : [];
};

const textOf = (element: Element | undefined): string | undefined => (element?.kind === "sentence" ? element.parts.map((part) => part.text).join("") : element?.kind === "chip" || element?.kind === "text" ? element.text : undefined);

/** The rows of a panel with the words each carries: its chip, else its cause, else the turn word on its ladder. */
export const rowsOf = (panel: Panel | undefined) =>
	childrenOf(panel).flatMap((id) => {
		const element = panel?.elements[id];

		if (element?.kind !== "wait-row") return [];

		const track = element.track == null ? undefined : panel?.elements[element.track];
		const cause = panel?.elements[`${id}-cause`];
		const chip = element.chip == null ? undefined : textOf(panel?.elements[element.chip]);

		return [{ title: element.title, chip: chip ?? textOf(cause) ?? (track?.kind === "step-track" ? track.label : undefined) }];
	});

/** The buttons of a row's detail, by label. */
export const buttonsOf = (panel: Panel | undefined, id: string) => {
	const bar = panel?.elements[`${id}-actions`];

	return bar?.kind === "action-bar" ? bar.children.flatMap((key) => { const button = panel?.elements[key];

 return button?.kind === "button" ? [{ key, ...button, primary: bar.default === key }] : []; }) : [];
};

export const landedIn = (panel: Panel | undefined) => Object.values(panel?.elements ?? {}).filter((element) => element.kind === "step-track" && element.tone === "green").length;

export const fixture = (todo: number, over: Partial<Row> = {}): Row => ({ todo, title: `Todo ${todo}`, place: "running", turn: "agent", rung: 2, skipped: false, chip: undefined, after: undefined, line: undefined, cause: undefined, agents: {}, step: undefined, wait: undefined, review: false, unlanded: [], ...over });

export const waitFixture = (todo: number, over: Partial<Wait> = {}): Wait => ({ todo, title: `Todo ${todo}`, text: "Which kind of work is this?", choices: ["docs", "fix"], steps: [], at: 0, step: "", cap: undefined, ...over });
