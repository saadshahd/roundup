import { copy as sharedCopy } from "../sharedCopy";

export const copy = {
  removePerson: (login: string) => `Remove @${login}`,
  signing: "Signing with your GitHub key",
  /** @prose */
  signedWith: (key: string) => `You signed with your GitHub key ${key}.`,
  /** @prose */
  readTo: (owner: string) => `Read these to @${owner}.`,
  waitingFor: (owner: string) => `Waiting for @${owner}…`,
  knockTitle: (workstream: string) => `Knock on ${workstream}`,
  cancel: sharedCopy.cancel,
  cancelling: "Cancelling…",
  alertAgentGone: sharedCopy.alertAgentGone,
  sharedBy: (owner: string) => `shared by @${owner}`,
  updated: (age: string) => `updated ${age} ago`,
  joined: sharedCopy.dotted,
  ownersMac: (owner: string) => `${owner}'s Mac`,
  macChip: (mac: string) => mac,
  openTerminal: (name: string) => `${name} Terminal`,
  writer: (login: string) => `@${login}`,
  via: (agent: string) => `via ${agent}`,
  editedNow: sharedCopy.justNow,
  /** @prose */
  unreachableUnsaved: (mac: string) => `${mac} is unreachable (asleep or offline) · not saved`,
  copyText: "Copy text",
  profile: (login: string) => `github.com/${login}`,
  profileUrl: (login: string) => `https://github.com/${login}`,
  wantsToJoin: " wants to join ",
  keyLead: "GitHub key",
  wordsLabel: "Compare 4 words",
  compare: (login: string) => `Compare 4 words: ask ${login} to read them from their screen.`,
  accept: "Accept",
  accepting: "Accepting…",
  deny: "Deny",
  denying: "Denying…",
  shareTitle: "Share",
  /** @prose */
  takesKnocksUntil: (at: number) => `Takes knocks until ${new Date(at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}`,
  people: "People",
  shareLink: "Share link",
  remove: sharedCopy.remove,
  revokeLink: "Revoke link",
  revoking: "Revoking…",
  /** @prose */
  linkClosed: "The link is closed.",
  done: sharedCopy.done,
} as const;
