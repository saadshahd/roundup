import type { Draft } from "@contracts/feedback/Draft";
import { copy } from "./copy";
import type { FeedbackFacts } from "../app/seam";

const engineModel = (engine?: string, model?: string) => [engine, model].filter(Boolean).join(" / ");

export const draftText = (text: string, draft: Pick<Draft, "calls" | "notes">): string => {
  const lines = [
    ...draft.calls.flatMap(call => {
      const who = engineModel(call.engine, call.model);

      return who ? [copy.callEngineModel(call.agent, who)] : [];
    }),
    ...draft.notes.flatMap(note => {
      const who = engineModel(note.engine, note.model);

      return who ? [copy.noteEngineModel(note.agent, who)] : [];
    }),
  ];

  return lines.length === 0 ? text : `${text.trimEnd()}\n\n### ${copy.engineModelHeading}\n${lines.join("\n")}`;
};

export const versionsText = (
  facts: FeedbackFacts | null,
  herdrCore: string | undefined,
  engines: readonly string[] = [],
): string =>
  [
    facts
      ? `roundup ${facts.version} (${facts.commit || copy.noCommit})`
      : "roundup",
    herdrCore ? `herdr-core ${herdrCore}` : null,
    ...engines,
    `macOS ${facts?.macos || copy.unknown}`,
  ]
    .filter(Boolean)
    .join(" · ");

const REPO = "https://github.com/saadshahd/roundup";

const CUT = "[…cut]";

const LIMIT = 6000;

const fitted = (body: string): string => {
  if (encodeURIComponent(body).length <= LIMIT) return body;

  let low = 0;
  let high = body.length;

  while (low < high) {
    const middle = Math.ceil((low + high) / 2);

    if (encodeURIComponent(whole(body, middle)).length <= LIMIT) low = middle;
    else high = middle - 1;
  }

  return whole(body, low);
};

const whole = (body: string, length: number): string => {
  const end = /[\uD800-\uDBFF]/.test(body.charAt(length - 1)) ? length - 1 : length;

  return `${body.slice(0, end)}${CUT}`;
};

const issuePath = (issue: number): string => `${REPO}/issues/${issue}`;

const newIssueUrl = (title: string, body: string): string => `${REPO}/issues/new?title=${encodeURIComponent(title)}&body=${encodeURIComponent(body)}`;

const issueBody = (text: string, versions: string, diagnostics: string): string =>
  `## What happened\n${text.trimEnd()}\n\n## Done when\nThe behaviour above no longer happens; a scenario and a test name it.\n\n## Diagnostics\n- ${versions}\n${diagnostics.trimEnd()}\n`;

export const browserUrl = (text: string, versions: string, diagnostics: string, issue: number | undefined): string => {
  if (issue !== undefined) return issuePath(issue);

  const title = [...(text.trim().split("\n")[0] ?? "")].slice(0, 70).join("");

  return newIssueUrl(title, fitted(issueBody(text, versions, diagnostics)));
};
