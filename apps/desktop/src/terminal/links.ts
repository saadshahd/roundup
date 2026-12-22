import { whenIdle } from "../app/idleChunks";
import { copy } from "./copy";
import { logFailure } from "../app/log";
import { RpcError } from "../app/seam";
import type { OpenTarget } from "../app/seam";

/** A printed web link, or a path as printed: absolute or relative, with the line (and ignored column) it was printed with. */
export type Printed = { kind: "url"; url: string } | { kind: "path"; path: string; line: number | null };

export type Found = { start: number; end: number; printed: Printed };

const LEADING = /^[("'[]+/;

const TRAILING = /[.,;)'"]+$/;

const PATH_TRAILING = /[.,;:)'"\]]+$/;

const PATH = /^(.+?)(?::(\d+)(?::\d+)?)?$/;

const EXTENSION = /\.[A-Za-z][A-Za-z0-9]*$/;

const LABEL = /^[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?$/;

const NOT_FOUND = -32001;

const REFUSED = -32002;

type Parse = typeof import("tldts").parse;

let parseHost: Parse | null = null;

/** The public suffix list is a separate chunk (entry budget R3800): a bare domain is a link once it has loaded. */
export const suffixesLoaded: Promise<void> = new Promise<void>(whenIdle).then(() => import("tldts")).then((module) => {
  parseHost = module.parse;
});

/** U365b: `https://` plus a printed token whose host has two or more labels and ends in an ICANN public suffix (bundled list, no lookup); null otherwise. */
export const bareDomainUrl = (token: string): string | null => {
  if (/^[/.~]|@|:/.test(token)) return null;

  const host = token.split(/[/?#]/, 1)[0] ?? "";
  const labels = host.split(".");

  if (labels.length < 2 || !labels.every((label) => LABEL.test(label))) return null;

  if (parseHost === null) return null;

  const parsed = parseHost(host, { allowPrivateDomains: false });

  return parsed.isIcann && parsed.domain !== null ? `https://${token}` : null;
};

const urlAt = (token: string, objectLinks: boolean): string | null =>
  (/^https?:\/\/\S/i.test(token) || (objectLinks && /^roundup:\/\/\S/i.test(token))) ? token.replace(TRAILING, "") : null;

const WRAPPED = /^https?:\/\/(?=roundup:\/\/\S)/i;

const ESCAPED_SPACES = /(?:\\ )+$/;

const pathAt = (token: string): Printed | null => {
  const parts = PATH.exec(token);
  const path = parts?.[1]?.replace(/\\ /g, " ");

  if (!path || path === "/") return null;

  if (path.includes("/") && path.split("/").every(part => /^\d+$/.test(part))) return null;

  if (!path.includes("/") && /@|^[A-Za-z][A-Za-z0-9+.-]*:/.test(path)) return null;

  if (!path.includes("/", path.startsWith("/") ? 1 : 0) && !EXTENSION.test(path) && !bareDomainUrl(path)) return null;

  return { kind: "path", path, line: parts?.[2] ? Number(parts[2]) : null };
};

/** U365: every web link and path in `text`, by character range; a token that is neither is no link. */
export const findTargets = (text: string, objectLinks = false): Found[] => {
  const found: Found[] = [];

  const tokens = /(?:\\ |\S)+/g;

  for (let match = tokens.exec(text); match; match = tokens.exec(text)) {
    let whole = match[0].replace(ESCAPED_SPACES, "");
    const lead = LEADING.exec(whole)?.[0].length ?? 0;

    if (whole.includes("\\ ") && whole[lead] !== "/") whole = /^\S+/.exec(whole)![0];

    tokens.lastIndex = match.index + whole.length;

    const token = whole.slice(lead);
    const start = match.index + lead;
    const wrapped = WRAPPED.exec(token)?.[0].length ?? 0;

    if (wrapped > 0) {
      if (!objectLinks) continue;

      const url = urlAt(token.slice(wrapped), true)!;

      found.push({ start, end: start + wrapped + url.length, printed: { kind: "url", url } });

      continue;
    }

    const url = urlAt(token, objectLinks);

    if (url !== null) {
      found.push({ start, end: start + url.length, printed: { kind: "url", url } });

      continue;
    }

    const trimmed = token.replace(PATH_TRAILING, "");
    const printed = pathAt(trimmed);

    if (printed) found.push({ start, end: start + trimmed.length, printed });
  }

  return found;
};

/** The absolute path a printed path means: a relative one is joined to `base` (the Agent's Worktree, or the Project folder), `.` and `..` folded. */
export const absolutePath = (path: string, base: string): string => {
  if (path === "~" || path.startsWith("~/")) return path;

  const parts: string[] = [];

  for (const part of (path.startsWith("/") ? path : `${base}/${path}`).split("/")) {
    if (part === "..") parts.pop();
    else if (part !== "" && part !== ".") parts.push(part);
  }

  return `/${parts.join("/")}`;
};

/** U6249c4: the absolute paths a printed path may mean, most likely first: against each of `bases`, then the home folder for a relative one. */
const homesOf = (path: string, bases: readonly string[]): string[] => {
  const relative = !path.startsWith("/") && !path.startsWith("~");

  return [...new Set([...bases.map((base) => absolutePath(path, base)), ...(relative ? [`~/${path}`] : [])])];
};

/** U8004b: the App's own refusal is plain; any other cause (platform internals) goes to the App log, and the notice names the link and one step. */
const openFailure = (thrown: Error, printed: Printed): string => {
  if (thrown instanceof RpcError && thrown.code === REFUSED) return thrown.message;

  logFailure(copy.openLinkLog, thrown);

  return copy.openFailed(printed.kind === "url" ? printed.url : printed.path);
};

const resolveBareDomainUrl = async (path: string, line: number | null): Promise<string | null> => {
  if (line !== null) return null;

  if (parseHost === null) await suffixesLoaded;

  return bareDomainUrl(path);
};

/**
 * U365b, U6249c4: opens a printed target through `openTarget`. A path is asked for against `bases` in order (the first is where it was printed: the Agent's Worktree or the Project folder), then the home folder; a bare domain that is missing opens as `https://` once, after the first miss.
 * Returns the failure line, or null: a path that exists nowhere is logged, not shown.
 */
export const openPrinted = async (
  openTarget: (target: OpenTarget) => Promise<void>,
  printed: Printed,
  bases: readonly string[],
): Promise<string | null> => {
  const tried: string[] = [];

  try {
    if (printed.kind === "url") {
      await openTarget(printed);

      return null;
    }

    const [first, ...rest] = homesOf(printed.path, bases);
    const url = await resolveBareDomainUrl(printed.path, printed.line);

    for (const [index, path] of [first!, ...rest].entries()) {
      try {
        await openTarget({ kind: "path", path, line: printed.line });

        return null;
      } catch (thrown) {
        if (!(thrown instanceof RpcError) || thrown.code !== NOT_FOUND) throw thrown;

        tried.push(path);
      }

      if (index === 0 && url !== null) {
        await openTarget({ kind: "url", url });

        return null;
      }
    }

    console.warn(copy.pathNotFound(printed.path, tried.join(", ")));

    return null;
  } catch (thrown) {
    if (!(thrown instanceof Error)) throw thrown;

    return openFailure(thrown, printed);
  }
};
