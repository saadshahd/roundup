import type { CallStatus } from "@contracts/agent/CallStatus";
import { copy } from "./copy";
import type { Done } from "./callPaths";
import type { Lens } from "./lens";
import type { ModuleGroup } from "./modules";
import type { DiffTarget } from "./NoteBatch";
import { entriesOf, kindWords, type Entry } from "./symbols";

export type Aim = { target: DiffTarget };

export type Unfold = { value: string; name: string; mark?: "+" | "−" | undefined; words: string; aim?: Aim | undefined; children: Unfold[] };

const markOf = (status: CallStatus | undefined) => status === "added" ? "+" : status === "removed" ? "−" : undefined;

const spoken = (status: CallStatus | undefined) => status === undefined || status === "unchanged" ? undefined : copy.callStatus[status];

const said = (name: string, ...parts: (string | undefined)[]) => parts.reduce<string>((text, part) => part ? copy.rowLabel(text, part) : text, name);

export const symbolRows = (entries: readonly Entry[]): Unfold[] => entries.map((entry, at) => ({ value: `s${at}`, name: entry.name, mark: markOf(entry.status), words: said(entry.name, kindWords(entry.kind), entry.status === "changed" ? undefined : spoken(entry.status)), aim: { target: { path: entry.path, side: entry.side, line: entry.span.start, span: entry.span } }, children: [] }));

export const unfoldedRows = (lens: Lens, item: ModuleGroup, done: readonly Done[]): Unfold[] => lens === "logic" ? symbolRows(entriesOf(done, item.files)) : [];
