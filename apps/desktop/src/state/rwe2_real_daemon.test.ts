import { afterEach, expect, it } from "vitest";
import { connectEvents } from "../app/events";
import { startRealDaemon } from "../testing/realDaemonFixture";
import type { StartedDaemon } from "../testing/realDaemonFixture";
import { createServedApp, spawnPrompted } from "../testing/realSeam";
import { doorOf } from "../testing/nodes";
import { createRailState } from "./rail";

let real: StartedDaemon | undefined;

afterEach(async () => {
  await real?.stop();
  real = undefined;
});

it("rwe2_a_blocker_added_and_both_todos_deleted_change_the_row_with_no_other_event", async () => {
  real = await startRealDaemon({}, false);
  const app = createServedApp(real.base);
  const events = await connectEvents(app);
  const rail = createRailState(app, events);
  const home = await app.rpc("rail.createWorkstream", { name: "Ship", parent: null });
  await app.rpc("rail.startDoor", { id: home.id });
  const worker = await spawnPrompted(app, real.dir, home.id, "worker");
  const waitsOf = () => doorOf(rail.nodes.find((node) => node.id === worker.id))?.waits.map((wait) => wait.name);
  await rail.settled();

  const blocker = await app.rpc("todo.create", { title: "blocker", body: null, blockers: null, owner: worker.id });
  const blocked = await app.rpc("todo.create", { title: "blocked", body: null, blockers: null, owner: worker.id });
  await app.rpc("todo.setBlockers", { id: blocked.id, blockers: [blocker.id] });
  await expect.poll(waitsOf).toEqual([`#${blocker.id}`]);

  await app.rpc("todo.delete", { ids: [blocker.id, blocked.id], operation: "rwe2" });
  await expect.poll(waitsOf).toEqual([]);
}, 180_000);
