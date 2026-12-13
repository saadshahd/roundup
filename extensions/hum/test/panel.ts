import type { Panel } from "../../../packages/contracts/generated/extension/Panel";

/** The rows of a panel, each with its State fact's value: HU88's full state text. */
export const rowsOf = (panel: Panel | undefined) => {
	const root = panel?.elements.root;
	const ids = root?.kind === "stack" ? root.children : [];

	return ids.flatMap((id) => {
		const element = panel?.elements[id];
		const state = panel?.elements[`${id}-state`];

		return element?.kind === "wait-row" ? [{ title: element.title, chip: state?.kind === "fact-row" ? state.value : undefined }] : [];
	});
};

/** The text of the panel's two lines: the heading, then the sentence's parts joined. */
export const linesOf = (panel: Panel | undefined): string[] =>
	((root) => (root?.kind === "stack" ? root.children : []))(panel?.elements[panel.root]).flatMap((id) => {
		const element = panel?.elements[id];

		return element?.kind === "heading" ? [element.text] : element?.kind === "sentence" ? [element.parts.map((part) => part.text).join("")] : [];
	});
