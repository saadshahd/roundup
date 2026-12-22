import type { HumConfig } from "../schema.ts";
import { DATA_RULE, fenced } from "./prose.ts";

export type ItemText = { readonly id: string; readonly title: string; readonly body: string };

export type ReadFile = { readonly path: string; readonly bytes: Uint8Array };

const textWithin = (bytes: Uint8Array, room: number): string => new TextDecoder().decode(bytes.subarray(0, room), { stream: true });

type Capped = { readonly shown: readonly { readonly path: string; readonly text: string }[]; readonly cut: readonly string[]; readonly room: number };

const withinCap = (files: readonly ReadFile[], maxBytes: number): Capped =>
	files.reduce<Capped>(
		({ shown, cut, room }, { path, bytes }) => ({
			shown: room > 0 ? [...shown, { path, text: textWithin(bytes, room) }] : shown,
			cut: bytes.length > room ? [...cut, path] : cut,
			room: Math.max(0, room - bytes.length),
		}),
		{ shown: [], cut: [], room: maxBytes },
	);

const filesSection = (files: readonly ReadFile[], maxBytes: number): string[] => {
	if (files.length === 0) return [];

	const { shown, cut } = withinCap(files, maxBytes);
	const named = (paths: readonly string[]): string => paths.map((path) => JSON.stringify(path)).join(", ");

	return [
		"## Files to judge the change against",
		"The repo's rules and the files the item names, as the base branch holds them.",
		...shown.map(({ path, text }) => `### ${JSON.stringify(path)}\n${fenced("file", text)}`),
		...(cut.length > 0 ? [`The cap of ${maxBytes} bytes cut ${named(cut)}: what lies past it is not shown.`] : []),
	];
};

export const reviewInput = (item: ItemText, diff: string, { diffLimit, reviewReads }: Pick<HumConfig, "diffLimit" | "reviewReads">, files: readonly ReadFile[]): string =>
	[`# Item ${item.id}: ${item.title}`, DATA_RULE, fenced("item", item.body.trim()), ...filesSection(files, reviewReads.maxBytes), `## The change`, fenced("diff", diff.slice(0, diffLimit))].join("\n\n");
