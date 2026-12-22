export type CapEntry = "run" | "answered";

export const runsSinceAnswer = (log: readonly CapEntry[]): number => log.length - (log.lastIndexOf("answered") + 1);

export const runCapReached = (log: readonly CapEntry[], cap: number): boolean => runsSinceAnswer(log) >= cap;

export const runCapAsk = (cap: number) => ({
	question: `Keep going? ${cap} runs since your last answer`,
	choices: ["Continue", "Stop"] as const,
});
