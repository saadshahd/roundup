import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  signing: "Signing with your GitHub key",
  /** @prose */
  signedWith: (key: string) => `You signed with your GitHub key ${key}.`,
  /** @prose */
  readTo: (owner: string) => `Read these to @${owner}.`,
  waitingFor: (owner: string) => `Waiting for @${owner}…`,
  knockTitle: (workstream: string) => `Knock on ${workstream}`,
  knockWords: "Compare 4 words",
  cancel: sharedCopy.cancel,
  cancelling: "Cancelling…",
  sharedBy: (owner: string) => `shared by @${owner}`,
  updated: (age: string) => `updated ${age} ago`,
  joined: sharedCopy.dotted,
  macChip: (mac: string) => mac,
  openTerminal: (name: string) => `${name} Terminal`,
  writer: (login: string) => `@${login}`,
  via: (agent: string) => `via ${agent}`,
  editedNow: sharedCopy.justNow,
  /** @prose */
  unreachableUnsaved: (mac: string) => `${mac} is unreachable (asleep or offline) · not saved`,
  copyText: "Copy text",
} as const;
