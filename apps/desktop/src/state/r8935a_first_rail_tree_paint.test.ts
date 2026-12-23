import { createRoot } from "solid-js";
import { expect, test } from "vitest";
import { createFakeApp } from "../testing/fakeApp";
import { workstream, NOW } from "../testing/nodes";
import { connectProject } from "./connectedProject";

test("r8935a_the_first_rail_tree_paints_before_the_project_settles", async () => {
  const app = createFakeApp();
  const release: (() => void)[] = [];
  const inFlight = new Set<string>();
  const ping = await app.rpc("daemon.ping", null);

  const pending = <T>(name: string, answer: T) => () => {
    inFlight.add(name);

    return new Promise<T>(resolve => release.push(() => { inFlight.delete(name); resolve(answer); }));
  };

  app.handlers["daemon.ping"] = pending("daemon.ping", ping);
  app.handlers["terminal.scheme"] = pending("terminal.scheme", null);
  app.handlers["rail.tree"] = () => [workstream("w1", { name: "First" })];
  let answerTerminals!: () => void;
  app.handlers["terminal.list"] = () => new Promise(resolve => { answerTerminals = () => resolve([]); });

  const connecting = createRoot(() => connectProject(app, { name: "p", path: "/p" }, () => false, () => NOW));

  await Promise.resolve();
  await Promise.resolve();
  expect([...inFlight].sort()).toEqual(["daemon.ping", "terminal.scheme"]);

  release.splice(0).forEach(each => each());

  const connected = await connecting;

  expect(connected.rail.nodes.map(node => node.id)).toEqual(["w1"]);
  expect(connected.unseen.any()).toBe(false);

  let settled = false;

  void connected.rail.settled().then(() => { settled = true; });
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(settled).toBe(false);

  answerTerminals();
  await connected.rail.settled();
  connected.stopTerminalScheme();
});
