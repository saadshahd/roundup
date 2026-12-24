const MAX_TEXT = 200;

export const clip = (text: string): string => {
	const letters = [...text];

	return letters.length <= MAX_TEXT ? text : `${letters.slice(0, MAX_TEXT - 1).join("")}…`;
};
