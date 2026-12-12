import type { Knock } from "@contracts/share/Knock";
import { mountRail } from "../rail/railFixture";
import { agent, door } from "../testing/nodes";

export const knock = (over: Partial<Knock> = {}): Knock => ({
  id: "k1", workstream: "ws", login: "alex", words: ["maple", "orbit", "canvas", "thunder"], fingerprint: "SHA256:3fQx9", state: "waiting", at: 0, ...over,
});

/** A shared Workstream "Audit" whose Door says `@alex knocks`, on a Daemon whose `share.knocks` answers `knocks`. */
export const mountKnocking = (knocks: () => Knock[]) => mountRail(
  [door("ws", "needs-you", "@alex knocks", { name: "Audit" }), agent("a", "needs-you", "Allow?", { parent: "ws" })],
  [],
  undefined, undefined, {}, [], undefined,
  app => {
    app.handlers["share.knocks"] = () => ({ knocks: knocks() });
    app.handlers["share.accept"] = () => null;
    app.handlers["share.deny"] = () => null;
  },
);
