import type { MadeItem } from "@contracts/links/MadeItem";
import { copy as sharedCopy } from "../sharedCopy";

const kindName = { pad: "Pad", file: "File" } as const;

const WORDS = 5;

export const copy = {
  openAgentDirectoryLog: "Directory open failed",
  openDeliverableLog: "Deliverable open failed",
  openFileLog: "File open failed",
  openLinkLog: "Link click failed",
  editor: sharedCopy.openInEditor,
  terminal: "Open Terminal here",
  expand: "Show links",
  collapse: "Hide links",
  moreName: (count: number) => `${count} more links`,
  lessName: "Show fewer links",
  less: "−",
  region: "Links",
  madeTooltip: (item: Pick<MadeItem, "kind" | "title">) => [`${kindName[item.kind]}:`, ...item.title.split(/\s+/).filter(Boolean)].slice(0, WORDS).join(" "),
};
