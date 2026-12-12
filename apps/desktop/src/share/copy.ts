export const copy = {
  knockTitle: (login: string, workstream: string) => `@${login} wants to join "${workstream}".`,
  profile: (login: string) => `github.com/${login}`,
  profileUrl: (login: string) => `https://github.com/${login}`,
  key: (fingerprint: string) => `Key ${fingerprint} is listed on GitHub.`,
  wordsLabel: "Knock words",
  askToRead: (login: string) => `Ask ${login} to read the words on their screen.`,
  accept: "Accept",
  accepting: "Accepting…",
  deny: "Deny",
  denying: "Denying…",
};
