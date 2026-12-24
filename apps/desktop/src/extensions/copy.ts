import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  beforeShow: "This Extension has not shown a panel yet.",
  panel: (name: string) => `${name} panel`,
  waits: "Waits",
  sending: sharedCopy.sending,
  dismiss: sharedCopy.cancel,
  off: (name: string, project: string) => `${name} is off in ${project}`,
  didNotStart: (name: string) => `${name} did not start`,
  isRestarting: (name: string) => `${name} is restarting`,
  turnItOn: "Turn it on to give it Todos.",
  selectFailed: (name: string, reason: string) => `Selecting ${name}: ${reason}`,
  turnOn: (name: string) => `Turn on ${name}`,
  moreLines: (lines: number, characters: number) => `${lines} more lines · ${characters} characters`,
  showEarlier: (count: number) => `Show ${count} earlier`,
  beat: (option: string) => `beat ${option}`,
  chart: "Workflow chart",
  chartFailed: "This Todo's chart did not draw.",
} as const;
