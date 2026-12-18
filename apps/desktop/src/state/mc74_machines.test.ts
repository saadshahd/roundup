import { createRoot, createSignal, getOwner, runWithOwner } from "solid-js";
import { expect, it } from "vitest";
import type { Machine } from "@contracts/machine/Machine";
import { createFakeApp } from "../testing/fakeApp";
import { createMachines } from "./machines";

const read = async (list: Machine[]) => {
  const app = createFakeApp();
  app.handlers["machine.list"] = () => ({ machines: list, version: "0.1.21" });

  // The user's choice is a write from outside any owner, as a click is.
  const { machines, owner, dispose } = createRoot(dispose => {
    const [tick] = createSignal(0);

    return { machines: createMachines(app, tick, () => null), owner: getOwner(), dispose };
  });

  runWithOwner(owner, () => machines.watch(() => true));
  await new Promise(resolve => setTimeout(resolve, 20));
  const seen = { any: machines.any(), names: machines.names() };
  dispose();

  return seen;
};

it("mc74_an_unreachable_only_machine_leaves_no_chip_on_a_local_agent", async () => {
  expect((await read([{ name: "dead", details: {}, reachable: false }])).any).toBe(false);
});

it("mc74_a_reachable_machine_brings_the_chip_back", async () => {
  expect((await read([{ name: "dead", details: {}, reachable: false }, { name: "box", details: {} }])).names).toEqual(["box"]);
});
