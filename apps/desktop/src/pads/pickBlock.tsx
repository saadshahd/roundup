import "./pickBlock.css";
import { render } from "@solidjs/web";
import { createSignal, untrack } from "solid-js";
import { ToggleChoices } from "../ui/ToggleChoices";
import type { ToggleChoice } from "../ui/ToggleChoices";
import { DeliveryLine } from "./blockSend";
import type { BlockPick, BlockSend, Delivery } from "./blockSend";
import { copy } from "./copy";
import { showUnreadable } from "./visualBlocks";
import type { VisualKind, VisualMount } from "./visualBlocks";

type PickOption = { letter: string; caption: string; kind: string; body: string };

type Parsed = { agent: string | null; options: PickOption[] } | { error: string };

const FENCE = /^(`{3,}|~{3,})\s*(\S*)\s*$/;

/** A table's `|---|---|` line, which draws no row. */
const isRule = (line: string) => line.includes("-") && /^\s*\|?[\s:|-]+\|?\s*$/.test(line);

/** The option's content as one block: a fence (its info string is the kind) or a table. */
const contentOf = (content: string): { kind: string; body: string } | null => {
  const lines = content.split("\n");
  const open = FENCE.exec(lines[0] ?? "");

  if (open) {
    const fence = open[1] ?? "```";
    const last = lines.length - 1;
    const closing = lines[last]?.trim() ?? "";

    if (last < 1 || closing.length < fence.length || closing !== fence.charAt(0).repeat(closing.length)) return null;

    return { kind: (open[2] ?? "").toLowerCase() || "code", body: lines.slice(1, last).join("\n") };
  }

  return lines.every((line) => line.trim().startsWith("|")) && !lines.every(isRule) ? { kind: "table", body: content } : null;
};

/** PK1: the block's text as 2 to 6 options, or the first failure in words. */
export const readPick = (text: string): Parsed => {
  const lines = text.split("\n");
  const agent = /^agent:\s*(.+?)\s*$/.exec(lines[0] ?? "")?.[1] ?? null;
  const groups: { caption: string; lines: string[] }[] = [];

  for (const line of lines.slice(agent === null ? 0 : 1)) {
    const heading = /^--- (.*)$/.exec(line);

    if (heading) groups.push({ caption: (heading[1] ?? "").trim(), lines: [] });
    else groups.at(-1)?.lines.push(line);
  }

  if (groups.length < 2 || groups.length > 6) return { error: copy.pickOptionCount(groups.length) };
  const options: PickOption[] = [];

  for (const [at, group] of groups.entries()) {
    const letter = String.fromCharCode(65 + at);
    const content = group.lines.join("\n").trim();

    if (group.caption === "") return { error: copy.pickNoCaption(letter) };

    if (content === "") return { error: copy.pickNoContent(letter) };
    const drawn = contentOf(content);

    if (!drawn) return { error: copy.pickNoKind(letter) };
    options.push({ letter, caption: group.caption, ...drawn });
  }

  return { agent, options };
};

const element = <Tag extends keyof HTMLElementTagNameMap>(tag: Tag, className?: string, text?: string) => {
  const node = document.createElement(tag);

  if (className) node.className = className;

  if (text !== undefined) node.textContent = text;

  return node;
};

const cells = (line: string) => line.trim().replace(/^\||\|$/g, "").split("|").map((cell) => cell.trim());

const tableOf = (body: string) => {
  const rows = body.split("\n").filter((line) => !isRule(line));
  const table = element("table", "pick-table");

  rows.forEach((line, at) => {
    const row = table.appendChild(element("tr"));

    for (const text of cells(line)) row.appendChild(element(at === 0 ? "th" : "td", undefined, text));
  });

  return table;
};

const pickBlockName = (place: { n: number; heading: string | null }) => `pick ${place.n}${place.heading === null ? "" : ` under “${place.heading}”`}`;

/** PK1 to PK3, PK10: the options of a `pick` block in one row, one click picks and sends, a click on another changes the pick. `kinds` draws each option's content as the Pad draws it alone. */
export const mountPick = (kinds: () => ReadonlyMap<string, VisualKind>, send: BlockSend, record?: BlockPick): VisualMount => (host, { text, place }) => {
  const parsed = readPick(text);

  host.classList.add("visual-pick");

  if ("error" in parsed) return showUnreadable(host, text, parsed.error);

  const releases: (() => void)[] = [];
  const earlier = record?.recorded(pickBlockName(place?.() ?? { n: 1, heading: null })) ?? null;
  const [picked, setPicked] = createSignal<string | null>(earlier);
  const [delivery, show] = createSignal<Delivery>(earlier === null ? { kind: "idle" } : { kind: "earlier", lead: copy.pickLead(earlier, false) });
  let pending: string | null = null;

  const mountContent = (option: PickOption) => (body: HTMLElement) => {
    const kind = kinds().get(option.kind);

    if (kind) releases.push(kind.mount(body, { text: option.body, readonly: true, replace: () => {} }));
    else if (option.kind === "table") body.appendChild(tableOf(option.body));
    else body.appendChild(element("pre", undefined, option.body));
  };

  const choices = parsed.options.map((option): ToggleChoice => ({
    value: option.letter,
    label: copy.pickOption(option.letter, option.caption),
    get class() {
      return ["pick-option", picked() === null ? "" : picked() === option.letter ? "is-picked" : "is-unpicked"].join(" ").trim();
    },
    content: <>
      <span class="pick-letter">{option.letter}</span>
      <span class="pick-caption">{option.caption}</span>
      <div class="pick-content" ref={mountContent(option)} />
    </>,
  }));

  const choose = (letter: string | null) => {
    const was = untrack(picked);

    if (letter === null || letter === was || letter === pending) return;
    const option = parsed.options.find((candidate) => candidate.letter === letter);
    const where = place?.() ?? { n: 1, heading: null };
    const changed = was !== null;
    const lead = copy.pickLead(letter, changed);

    pending = letter;

    const cb = (next: Delivery) => {
      if (next.kind !== "sending") pending = null;

      if (next.kind === "sent") show({ ...next, lead });
      else show(next);
    };

    if (record?.active()) {
      record.pick(pickBlockName(where), letter, copy.pickFill(letter, option?.caption ?? "", where, changed), cb, () => { setPicked(letter); });

      return;
    }

    send(parsed.agent, copy.pickFill(letter, option?.caption ?? "", where, changed), (next) => {
      if (next.kind !== "sending") pending = null;

      if (next.kind === "sent") {
        setPicked(letter);
        show({ ...next, lead });
      } else show(next);
    }, "of");
  };

  const dispose = render(() => (
    <>
    <ToggleChoices
      class="pick-row"
      label={copy.pickBlock}
      choices={choices}
      value={picked()}
      onValueChange={choose}
    />
    <DeliveryLine delivery={delivery()} />
    </>
  ), host);

  return () => {
    dispose();
    releases.forEach((release) => release());
  };
};
