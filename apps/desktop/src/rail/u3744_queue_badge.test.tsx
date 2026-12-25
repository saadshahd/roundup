import { cleanup, fireEvent, screen, waitFor } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { RpcError } from "../app/seam";
import { event, workstream } from "../testing/nodes";
import { mountRail, railCallsTo, rowOf } from "./railFixture";

afterEach(cleanup);

const tree = () => [workstream("w1", { name: "one" }), workstream("w2", { name: "two" }), workstream("w3", { name: "three" })];

const waiting = (...todos: [string, number][]) => ({ entries: todos.map(([id, todo]) => ({ workstream: id, start: { kind: "afterTodo" as const, todo } })) });

const badge = (name: string) => rowOf(name).querySelector(".row-state [role=img]")?.getAttribute("aria-label")?.match(/after #\d+/)?.[0] ?? null;

const openMenu = (name: string) => fireEvent.contextMenu(rowOf(name), { clientX: 10, clientY: 10 });

it("u3744_a_waiting_row_shows_its_todo_and_loses_it_when_started", async () => {
  let entries: [string, number][] = [["w1", 7], ["w2", 8]];
  const { app } = await mountRail([]);

  app.handlers["rail.tree"] = () => tree();
  app.handlers["workstream.queue"] = () => waiting(...entries);
  app.emit(event({ name: "rail.changed" }));

  await waitFor(() => expect(badge("one")).not.toBeNull());
  expect(badge("two")).not.toBeNull();
  expect(badge("three")).toBeNull();

  entries = [entries[1]!];
  app.emit(event({ name: "workstream.queueChanged" }));

  await waitFor(() => expect(badge("one")).toBeNull());
  expect(badge("two")).not.toBeNull();
});

it("u3744_the_row_menu_calls_one_method_per_choice", async () => {
  const { app } = await mountRail([]);

  app.handlers["rail.tree"] = () => tree();
  app.handlers["workstream.queue"] = () => waiting(["w1", 7], ["w2", 8]);
  app.handlers["workstream.startNow"] = () => workstream("w1");
  app.handlers["workstream.dequeue"] = () => null;
  app.emit(event({ name: "rail.changed" }));
  await waitFor(() => expect(badge("two")).not.toBeNull());

  openMenu("two");
  await app.pickMenu("Remove from queue");
  openMenu("one");
  await app.pickMenu("Start now");

  await waitFor(() => expect(railCallsTo(app, "workstream.startNow")).toHaveLength(1));
  expect(railCallsTo(app, "workstream.dequeue")).toEqual([{ workstream: "w2" }]);
  expect(railCallsTo(app, "workstream.startNow")).toEqual([{ workstream: "w1" }]);
});

it("u3744_a_failure_shows_its_cause_on_the_row", async () => {
  const { app } = await mountRail([]);

  app.handlers["rail.tree"] = () => tree();
  app.handlers["workstream.queue"] = () => waiting(["w1", 7]);
  app.handlers["workstream.startNow"] = () => { throw new RpcError(-32003, "no terminal to start"); };

  app.emit(event({ name: "rail.changed" }));
  await waitFor(() => expect(badge("one")).not.toBeNull());

  openMenu("one");
  await app.pickMenu("Start now");

  expect(await screen.findByText("no terminal to start")).toBeTruthy();
});
