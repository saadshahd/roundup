import { cleanup } from "@solidjs/testing-library";
import { afterEach } from "vitest";
import type { OpenKnock } from "@contracts/share/OpenKnock";
import type { ShareCopy } from "@contracts/share/ShareCopy";
import type { RpcMethodName } from "@contracts/methods";
import type { Handlers } from "../testing/fakeApp";
import { mountApp } from "../testing/appFixture";

afterEach(cleanup);

export const knockOf = (over: Partial<OpenKnock> = {}): OpenKnock => ({ link: "rup://x", key: null, words: null, state: "proving", cause: null, ...over });

export const shareCopy: ShareCopy = {
  at: 0, up: true,
  snapshot: { workstream: "w1", name: "Audit", owner: "saadshahd", agents: [
    { name: "Door", status: "working", login: "saadshahd", mac: "saad's Mac" },
    { name: "alpha", status: "working", login: "alex", mac: "alex's Mac" },
  ] },
};

/** The real App over a fake Daemon, in a window holding the Share link `rup://x` as Guest `alex` of `@saadshahd`'s "Audit". */
export const mountGuest = async (handlers: Handlers) => {
  const { app } = await mountApp(fake => Object.assign(fake.handlers, handlers), () => 0, true, { link: "rup://x", login: "alex", owner: "saadshahd", workstream: "Audit" });
  const sent = (method: RpcMethodName) => app.calls.filter(call => call.method === method);

  return { app, calls: (method: RpcMethodName) => sent(method).length, params: (method: RpcMethodName) => sent(method)[0]?.params };
};
