import { cleanup, render, screen } from "@solidjs/testing-library";
import { afterEach, expect, it } from "vitest";
import { ConnectedProjectContext, connectProject } from "./state/connectedProject";
import { createFakeApp } from "./testing/fakeApp";
import { agent } from "./testing/nodes";
import { ToastHost } from "./testing/toastHost";
import { Inbox } from "./inbox/Inbox";
import { Pads } from "./pads/Pads";
import { ReportsPane } from "./reports/ReportsPane";
import { MachinesSettings } from "./settings/MachinesSettings";
import { createExtensionRows } from "./settings/AllExtensions";
import { ExtensionTabs } from "./settings/ExtensionPage";
import { Tabs } from "./ui/Tabs";
import type { RpcMethodName } from "@contracts/methods";
import type { JSX } from "@solidjs/web";
import type { ConnectedProject } from "./state/connectedProject";

afterEach(cleanup);

const unanswered = () => new Promise<never>(() => {});

const cases: [string, RpcMethodName, (c: ConnectedProject, app: ReturnType<typeof createFakeApp>) => JSX.Element, RegExp][] = [
  ["inbox", "todo.list", () => <Inbox />, /Nothing needs you/],
  ["pads", "pad.list", () => <Pads />, /Nothing waits on you|^0 other/],
  ["reports", "feedback.drafts", () => <ReportsPane agent="a" />, /No reports drafted/],
  ["machines", "machine.list", (_c, app) => <MachinesSettings app={app as never} project={() => "/p"} />, /Not connected/],
  ["extensions", "extension.list", c => { const e = createExtensionRows(() => c);

 return <Tabs.Root><Tabs.List><ExtensionTabs entries={e.entries()} project="p" /></Tabs.List></Tabs.Root>; }, /\(0\)/],
];

it.each(cases)("unk1_%s_says_nothing_false_while_%s_is_pending", async (_name, method, screenOf, wrong) => {
  const app = createFakeApp();
  app.handlers["rail.tree"] = () => [agent("a", "working", "go", { name: "alpha" })];
  app.handlers["terminal.list"] = () => [];
  app.handlers["pad.list"] = () => [];
  app.handlers["todo.unread"] = () => [];
  app.handlers["todo.list"] = () => [];
  app.handlers["machine.sshHosts"] = () => [];
  app.handlers[method] = unanswered;
  const connected = await connectProject(app, { name: "p", path: "/p" }, () => false, () => 0);
  render(() => <ToastHost><ConnectedProjectContext value={connected}>{screenOf(connected, app)}</ConnectedProjectContext></ToastHost>);
  await new Promise(done => setTimeout(done, 300));
  expect(app.calls.some(call => call.method === method)).toBe(true);
  expect(screen.queryAllByText(wrong).map(e => e.textContent)).toEqual([]);
});
