import { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, it } from "vitest";
import type { Event as DaemonEvent } from "@contracts/Event";
import { connectEvents } from "./events";
import { createTauriApp } from "./tauri";

afterEach(clearMocks);

const actor = { kind: "user", id: "you", parent: null } as const;

const resources = (id: string, seq: number): DaemonEvent => ({ actor, name: "agent.resourcesChanged", data: { id, load: null }, seq });

const made = (id: string, seq: number): DaemonEvent => ({ actor, name: "pad.deleted", data: { name: id }, seq });

it("fp11555a_replay_keeps_the_latest_resources_changed_per_agent", async () => {
  const saved: DaemonEvent[] = [];
  let seq = 0;

  for (let round = 0; round < 10; round++) {
    for (let agent = 0; agent < 10; agent++) saved.push(resources(`a${agent}`, ++seq));

    saved.push(made(`m${round}`, ++seq));
  }

  mockIPC((command, args) => {
    if (command !== "subscribe" || !args || !("channel" in args) || !(args.channel instanceof Channel)) return null;
    saved.forEach(args.channel.onmessage);

    return seq;
  });

  const events = await connectEvents(createTauriApp().forProject("/p"));
  const early: DaemonEvent[] = [];
  events.subscribe(event => early.push(event));
  const heard: DaemonEvent[] = [];
  events.subscribe(event => heard.push(event), { replay: true });

  const latest = saved.filter(event => event.name === "agent.resourcesChanged").slice(-10);
  const others = saved.filter(event => event.name !== "agent.resourcesChanged");

  expect(heard.filter(event => event.name === "agent.resourcesChanged")).toEqual(latest);
  expect(heard.filter(event => event.name !== "agent.resourcesChanged")).toEqual(others);
  expect(heard).toHaveLength(20);
  expect(early).toEqual([]);
});
