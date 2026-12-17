import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  copyDraftFailure: sharedCopy.copyDraftFailure,
  needsYou: sharedCopy.needsYou,
  needYou: sharedCopy.needYou,
  inboxEmpty: sharedCopy.inboxEmpty,
  inboxRow: (agent: string, todo: string) => `${agent} on ${todo}`,
  /** U3742: a Todo's unread comments are one row, counted when more than one. */
  inboxThreadLine: (count: number, line: string) => [count > 1 ? `${count} comments` : "", line].filter(Boolean).join(" · "),
  askQueue: sharedCopy.waiting,
  askQueueCount: (count: number) => `${count} waiting`,
  quick: sharedCopy.quick,
  deep: sharedCopy.deep,
  weightWait: sharedCopy.dotted,
  anAgent: "an Agent",
  inboxRetry: "Retry Inbox",
  inboxOpen: sharedCopy.openDraft,
  inboxLastStep: "Last step",
  snooze: sharedCopy.snooze,
  unsnooze: sharedCopy.unsnooze,
  snoozed: "Snoozed",
  until: (time: string) => `until ${time}`,
  retry: sharedCopy.retry,
  copy: sharedCopy.copy,
} as const;
