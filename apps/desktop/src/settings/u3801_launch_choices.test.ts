import { afterEach, expect, it } from "vitest";
import { agent, workstream } from "../testing/nodes";
import { connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { saveAppSettings } from "./preferences";
import { armStartEngine } from "./startEngine";

afterEach(() => { localStorage.clear(); armStartEngine(null, ""); });

const connect = async (path = "/p", resume = false) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => resume ? [workstream("door", { can_resume: true, model: "kept-model" })] : [];
  app.handlers["agent.spawn"] = () => agent("new", "working", "starting");
  app.handlers["rail.startDoor"] = () => workstream("door");
  app.handlers["agent.resume"] = () => agent("agent", "working", "starting");
  const connected = await connectProject(app, { name: "p", path }, () => true, Date.now);

  return { app, connected };
};

it("u3801_a_chosen_mode_rides_start_and_resume", async () => {
  const { app, connected } = await connect();
  await saveAppSettings({ permissionMode: "plan" });
  await connected.app.rpc("agent.spawn", { cwd: "/p", prompt: null, parent: null });
  await connected.app.rpc("rail.startDoor", { id: "door" });
  await connected.app.rpc("agent.resume", { id: "agent" });
  expect(app.calls.slice(-3).map(call => call.params)).toEqual([
    { cwd: "/p", prompt: null, parent: null, permissionMode: "plan" }, { id: "door", permissionMode: "plan" },
    { id: "agent", permissionMode: "plan" },
  ]);
  connected.stopTerminalScheme();
});

it("u3801_the_default_choice_sends_no_mode", async () => {
  const { app, connected } = await connect();
  await saveAppSettings({ permissionMode: "acceptEdits" });
  await saveAppSettings({ permissionMode: "" });
  await connected.app.rpc("agent.spawn", { cwd: "/p", prompt: null, parent: null });
  await connected.app.rpc("rail.startDoor", { id: "door" });
  await connected.app.rpc("agent.resume", { id: "agent" });
  expect(app.calls.slice(-3).map(call => call.params)).toEqual([
    { cwd: "/p", prompt: null, parent: null }, { id: "door" }, { id: "agent" },
  ]);
  connected.stopTerminalScheme();
});

it("u3801_yolo_ignores_the_choice", async () => {
  const { app, connected } = await connect();
  await saveAppSettings({ permissionMode: "plan" });
  await connected.app.rpc("agent.resume", { id: "agent", mode: "yolo" });
  expect(app.calls.at(-1)?.params).toEqual({ id: "agent", mode: "yolo" });
  connected.stopTerminalScheme();
});

it("u3802_engine_and_model_ride_a_new_agent", async () => {
  localStorage.setItem("roundup:app-settings", JSON.stringify({ engine: "legacy-engine", model: "legacy-model", engineLabel: "Legacy", modelLabel: "Old" }));
  const { app, connected } = await connect();
  await connected.app.rpc("agent.spawn", { cwd: "/p", prompt: null, parent: null, engine: "offered-engine", model: "offered-model" });
  await connected.app.rpc("rail.startDoor", { id: "door", engine: "offered-engine", model: "offered-model" });
  await connected.app.rpc("agent.spawn", { cwd: "/p", prompt: null, parent: null, model: "one-off" });
  await connected.app.rpc("agent.spawn", { cwd: "/p", prompt: null, parent: null, model: null });
  await connected.app.rpc("rail.startDoor", { id: "door" });
  await connected.app.rpc("agent.resume", { id: "agent" });
  expect(app.calls.slice(-6).map(call => call.params)).toEqual([
    { cwd: "/p", prompt: null, parent: null, engine: "offered-engine", model: "offered-model" },
    { id: "door", engine: "offered-engine", model: "offered-model" },
    { cwd: "/p", prompt: null, parent: null, model: "one-off" },
    { cwd: "/p", prompt: null, parent: null, model: null },
    { id: "door" },
    { id: "agent" },
  ]);
  connected.stopTerminalScheme();
});

it("u8335_a_start_that_names_an_engine_keeps_it_over_the_app_default", async () => {
  const { app, connected } = await connect();
  armStartEngine("agent.spawn", "menu-engine");
  await connected.app.rpc("agent.spawn", { cwd: "/p", prompt: null, parent: null, engine: "own-engine" });
  expect(app.calls.at(-1)?.params).toEqual({ cwd: "/p", prompt: null, parent: null, engine: "own-engine" });
  connected.stopTerminalScheme();
});

it("u3806_every_open_tab_sees_a_change", async () => {
  const first = await connect();
  const second = await connect("/other-project");
  await saveAppSettings({ permissionMode: "auto" });
  await first.connected.app.rpc("rail.startDoor", { id: "first" });
  await second.connected.app.rpc("rail.startDoor", { id: "second" });
  expect(first.app.calls.at(-1)?.params).toEqual({ id: "first", permissionMode: "auto" });
  expect(second.app.calls.at(-1)?.params).toEqual({ id: "second", permissionMode: "auto" });
  first.connected.stopTerminalScheme();
  second.connected.stopTerminalScheme();
});

it("u3802_a_saved_door_resumes_its_model_instead_of_the_new_agent_default", async () => {
  const { app, connected } = await connect("/p", true);
  await saveAppSettings({ permissionMode: "plan" });
  armStartEngine("rail.startDoor", "new-engine");
  await connected.app.rpc("rail.startDoor", { id: "door" });
  expect(app.calls.at(-1)?.params).toEqual({ id: "door", permissionMode: "plan" });
  connected.stopTerminalScheme();
});
