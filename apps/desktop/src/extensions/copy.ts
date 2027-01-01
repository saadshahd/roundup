import { copy as sharedCopy, word } from "../sharedCopy";

export const copy = {
  tooLong: (max: number) => `Keep it to ${max.toLocaleString()} characters or fewer. It is not sent.`,
  pickTodo: "Pick a Todo to see its path.",
  beforeShow: "This Extension has not shown a panel yet.",
  panel: (name: string) => `${name} panel`,
  waits: "Waits",
  sending: sharedCopy.sending,
  moveUp: sharedCopy.moveUp,
  moveDown: sharedCopy.moveDown,
  dismiss: sharedCopy.cancel,
  off: (name: string, project: string) => `${name} is off in ${project}`,
  didNotStart: (name: string) => `${name} did not start`,
  restarting: (name: string) => `${name} is restarting`,
  turnItOn: "Turn it on to give it Todos.",
  selectFailed: (name: string, reason: string) => `Selecting ${name}: ${reason}`,
  turnOn: (name: string) => `Turn on ${name}`,
  moreLines: (lines: number, characters: number) => `${lines} more lines · ${characters} characters`,
  showEarlier: (count: number) => `Show ${count} earlier`,
  copyBranch: "Copy branch name",
  beat: (option: string) => `beat ${option}`,
  tick: (name: string) => `Select ${name}`,
  you: sharedCopy.you,
  nobody: sharedCopy.unassigned,
  peek: "Peek",
  close: "Esc",
  send: "⌘↵",
  noInitial: sharedCopy.missing,
  chart: "Workflow chart",
  chartFailed: "This Todo's chart did not draw.",
  back: "‹ Back",
  path: "Progress",
  facts: "Facts",
  marks: { done: word.done, now: "Now", "now-yours": "Now, yours", failed: sharedCopy.draftStatus.failed, next: sharedCopy.next, optional: "Next, optional", skipped: "Skipped", added: "Added", "at-fault": "At fault" } as const,
  optional: "optional",
  noteThen: " · ",
  now: sharedCopy.now,
  foldCount: (count: number) => String(count),
  age: (at: number, now: number) => {
    const minutes = Math.max(0, Math.floor((now - at) / 60_000));
    const unit = minutes < 60 ? "minute" : minutes < 1440 ? "hour" : "day";
    const value = unit === "minute" ? minutes : Math.floor(minutes / (unit === "hour" ? 60 : 1440));

    return new Intl.RelativeTimeFormat(undefined, { numeric: "auto" }).format(-value, unit);
  },
} as const;
