import type { Status } from "@contracts/Status";
import { KindGlyph } from "../ink/KindGlyph";
import { copy } from "./copy";

const DIRECTION = /[‪-‮⁦-⁩]/g;

const WORDS = { error: copy.error, "needs-you": copy.needsYou, blocked: copy.blocked, working: copy.working, idle: copy.idle, done: copy.done } as const;

// Markup in a program's label stays characters: every surface renders it as a text node.
export const statusText = (status: Status): string => status.label.replace(DIRECTION, "").trim() || WORDS[status.kind];

export const tabLabel = (name: string, status: Status | undefined): string => status ? copy.tabWithStatus(name, statusText(status)) : name;

export const ProgramStatusMark = (props: { status: Status }) => <span class="terminal-tab-program" data-program-status={props.status.kind}><KindGlyph kind={props.status.kind} /></span>;
