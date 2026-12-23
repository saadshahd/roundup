import { useBrowserStorage } from "../state/storage";
import { questionProbe } from "../testing/menuProbe";
import { createSignal, For } from "solid-js";
import { render } from "@solidjs/web";
import { ConnectedProjectContext, connectProject } from "../state/connectedProject";
import { createFakeApp } from "../testing/fakeApp";
import { DrawerHost } from "../drawer/DrawerHost";
import { Tabs } from "../ui/Tabs";
import { Strip } from "./Strip";
import type { StripTab } from "./tab";
import "../tokens.css";
import "../styles.css";

useBrowserStorage(window.localStorage);

const app = createFakeApp();

window.__question = questionProbe;

app.handlers['project.get'] = () => ({ worktrees: { on: false, check: null }, mcp: { on: true }, machine: null, models: { roles: [{ role: 'door', engine: null, model: null, effort: null }] } });

app.handlers['models.list'] = () => ({ engines: [{ id: 'test-engine', label: 'Test Engine', models: [{ id: 'opus', label: 'Authored 雪 Model' }], efforts: [{ id: 'high', label: 'High' }] }] });

const connected = await connectProject(app, { path: '/fixture', name: 'Fixture' }, () => true, () => 0);

await connected.rail.settled();

const Fixture = () => {
  const initial: StripTab[] = Array.from({ length: 8 }, (_, at) => ({
    path: `/project ${at} 雪`, name: `Project number ${at}`, base: `Project number ${at}`, busy: false, exitText: null,
    causes: [], needsYou: at === 1 ? 1 : 0, error: at === 7 ? 1 : 0, running: ['Authored Agent'],
  }));

  const [tabs, setTabs] = createSignal(initial);

  const [active, setActive] = createSignal(initial[0]!.path);
  const [marks, setMarks] = createSignal(0);
  const reverse = new URLSearchParams(location.search).has('reverse');

  const Top = () => <>
    <div style={{ height: 'calc(var(--space-6) * 2)', width: 'calc(var(--space-6) * 10)' }}>
      <Strip app={app} tabs={tabs()} active={active()} onSelect={setActive}
        onMark={(path) => { setActive(path); setMarks(marks() + 1); }}
        onRename={async (path, name) => {
          setTabs(tabs().map(tab => tab.path === path ? { ...tab, name, base: name } : tab));

          return { path, name, revision: 0, status: "acknowledged", project: { path, name } };
        }}
        onClose={(path) => { const next = tabs().filter(tab => tab.path !== path); setTabs(next);

 if (active() === path) setActive(next[0]!.path); }}
        onReorder={() => {}} alerts={{ level: () => "all", set: () => {} }}
        onChoose={() => {}} onDay={() => {}} />
    </div>
  </>;

  const Draw = () => <div><DrawerHost drawer={connected.drawer} reducedMotion={() => true} /></div>;

  return <ConnectedProjectContext value={connected}>
    <Tabs.Root value={active()} onValueChange={({ value }) => setActive(value)} activationMode="manual"
      ids={{ trigger: value => `tab-${encodeURIComponent(value)}`, content: value => `panel-${encodeURIComponent(value)}` }}>
      <button data-button="quiet" id="origin" onClick={() => connected.drawer.open(() => <>
        <p>Unchanged Drawer content</p><input aria-label="Drawer input" /><textarea aria-label="Drawer text" />
        <div contenteditable="true" tabindex={0}>Editable content</div>
      </>)}>Open Drawer</button>
      <input aria-label="Outside field" />
      <div class="xterm" tabindex={0}>Terminal</div>
      {reverse ? <><Draw /><Top /></> : <><Top /><Draw /></>}
      <For each={tabs()}>{tab => <Tabs.Content value={tab.path}>Real content: {tab.name}</Tabs.Content>}</For>
      <output data-marks>{marks()}</output>
    </Tabs.Root>
  </ConnectedProjectContext>;
};

render(() => <Fixture />, document.getElementById('root')!);
