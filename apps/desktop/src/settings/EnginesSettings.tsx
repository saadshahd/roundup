import { createSignal, untrack, For, onSettled, Show } from "solid-js";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import type { EngineRow } from "@contracts/engines/EngineRow";
import type { JSX } from "@solidjs/web";
import type { App } from "../app/seam";
import { failureOf } from "../app/failureOf";
import { createMessageToast } from "../ink/messageToast";
import { Icon } from "../ink/Icon";
import { BusyButton } from "../ui/BusyButton";
import { Disclosure } from "../ui/Disclosure";
import { Progress } from "../ui/Progress";
import { Switch } from "../ui/Switch";
import { Sortable } from "../ui/sortable";
import { EngineMark } from "../ink/EngineMark";
import { copy } from "./copy";
import { SettingsGroup } from "./SettingsShell";

const known = (row: EngineRow) => row.limits.filter(limit => limit.known);

const failedLine = (row: EngineRow) => copy.enginesFailed(row.read_at, known(row).length ? Math.min(...known(row).map(limit => limit.remaining_pct)) : null);

const Limits = (props: { row: EngineRow }) => (
  <For each={known(props.row)}>{limit => <div class="settings-engine-limit" role="group" aria-label={limit.label}>
    <span class="settings-engine-limit-name">{limit.label}</span>
    <Show when={!limit.out} fallback={<><span class="settings-engine-out">{copy.enginesOut}</span><span class="settings-engine-when">{copy.enginesBack(limit.resets_at)}</span></>}>
      <Progress label={limit.label} value={limit.remaining_pct} max={100}><span class="settings-engine-left">{copy.enginesLeft(limit.remaining_pct)}</span></Progress>
      <span class="settings-engine-when">{copy.enginesResets(limit.resets_at)}</span>
    </Show>
  </div>}</For>
);

const Body = (props: { row: EngineRow }) => (
  <Show when={props.row.installed} fallback={<p class="settings-engine-note">{copy.enginesNotInstalled}</p>}>
    <Show when={props.row.failed !== null}><p class="settings-engine-note">{failedLine(props.row)}</p></Show>
    <Show when={props.row.free} fallback={<Show when={known(props.row).length > 0 || props.row.failed !== null} fallback={<p class="settings-engine-note">{copy.enginesReading}</p>}><Show when={props.row.failed === null}><Limits row={props.row} /></Show></Show>}>
      <p class="settings-engine-note">{copy.enginesFree}</p>
    </Show>
  </Show>
);

export const EnginesSettings = (props: { app: App; project: string }) => {
  const calls = () => untrack(() => props.app.forProject(props.project));
  const [status, setStatus] = createSignal<EnginesStatus | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [reading, setReading] = createSignal(false);

  const take = async (call: () => Promise<EnginesStatus>) => {
    const message = await failureOf(async () => { setStatus(await call()); });

    setFailure(message);
  };

  onSettled(() => void take(() => calls().rpc("engines.status", null)));

  const turn = async (engine: string, on: boolean) => {
    const message = await failureOf(() => calls().rpc("engines.setOn", { engine, on }));

    if (message !== null) return setFailure(message);

    await take(() => calls().rpc("engines.status", null));
  };

  const readAgain = async () => {
    setReading(true);
    await take(() => calls().rpc("engines.read", null));
    setReading(false);
  };

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const [moved, setMoved] = createSignal("");

  const reorder = async (ids: string[], engine: string) => {
    const current = status();
    const row = current?.engines.find(own => own.engine === engine);

    if (!current || !row) return;

    const order = [...ids, ...current.engines.filter(own => !ids.includes(own.engine)).map(own => own.engine)];
    const message = await failureOf(() => calls().rpc("engines.setOrder", { order }));

    if (message !== null) return setFailure(message);

    await take(() => calls().rpc("engines.status", null));
    setMoved(copy.enginesMoved(row.label, order.indexOf(engine) + 1, order.length));
  };

  const step = (event: KeyboardEvent, ids: string[], engine: string) => {
    const by = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
    const from = ids.indexOf(engine);
    const to = from + by;

    if (!event.altKey || by === 0 || to < 0 || to >= ids.length) return;

    event.preventDefault();

    const next = [...ids];

    next.splice(from, 1);
    next.splice(to, 0, engine);
    void reorder(next, engine);
  };

  const labelOf = (engine: string) => status()?.engines.find(row => row.engine === engine)?.label ?? engine;

  return <Show when={status()}>{current => <>
    <SettingsGroup name={copy.settingsEngines} hideHeading>
      <div class="settings-engines-top">
        <Show when={current().pick} fallback={<>
          <p class="settings-engines-pick">{copy.enginesNone}</p>
          <Show when={current().wait}>{wait => <p class="settings-hint">{copy.enginesWait(wait().label, wait().back, Date.now())}</p>}</Show>
        </>}>{pick => <>
          <p class="settings-engines-pick">{copy.enginesStart(pick().label)}</p>
          <p class="settings-hint">{copy.enginesWhy(pick().why)}</p>
        </>}</Show>
      </div>
      {(() => {
        const movable = () => current().engines.filter(row => !row.free);
        const ids = () => movable().map(row => row.engine);

        const card = (row: EngineRow, handle?: JSX.Element) => <>
          <div class="settings-engine-head">
            {handle}
            <span class="settings-engine-name"><EngineMark engine={row.engine} />{row.label}</span>
            <span class="settings-engine-plan">{row.plan}</span>
            <Switch checked={row.on} disabled={!row.installed} onCheckedChange={on => void turn(row.engine, on)}><span class="settings-visually-hidden">{copy.enginesSwitch(row.label)}</span></Switch>
          </div>
          <Body row={row} />
        </>;

        return <>
          <Sortable.Root plain ids={ids()} onOrderChange={(next, engine) => void reorder(next, engine)}>
            <For each={movable()}>{(row, at) => <Sortable.Item id={row.engine} index={at()}>{sort => <div class="settings-engine-row" role="group" aria-label={row.label} ref={sort.ref}>
              {card(row, <button type="button" class="settings-engine-handle" aria-label={copy.enginesMove(row.label)} ref={sort.handleRef} onKeyDown={event => step(event, ids(), row.engine)}><Icon name="equal" /></button>)}
            </div>}</Sortable.Item>}</For>
          </Sortable.Root>
          <For each={current().engines.filter(row => row.free)}>{row => <div class="settings-engine-row" role="group" aria-label={row.label}>{card(row)}</div>}</For>
          <p class="settings-visually-hidden" role="status" aria-live="polite">{moved()}</p>
        </>;
      })()}
      <div class="settings-engines-read">
        <span>{copy.enginesRead(current().read_at)}</span>
        <BusyButton kind="icon" aria-label={copy.enginesReadAgain} busyLabel={copy.enginesReadingNow} busy={reading()} onClick={() => void readAgain()}><Icon name="rotate-cw" /></BusyButton>
      </div>
    </SettingsGroup>
    <Disclosure class="settings-engines-fold" label={copy.enginesPicks}>
      <dl class="settings-engines-rules"><div><dt>{copy.enginesRuleMost}</dt><dd>{copy.enginesRuleMostLine}</dd></div><div><dt>{copy.enginesRuleOut}</dt><dd>{copy.enginesRuleOutLine}</dd></div><div><dt>{copy.enginesRuleFree}</dt><dd>{copy.enginesRuleFreeLine}</dd></div><div><dt>{copy.enginesRuleOff}</dt><dd>{copy.enginesRuleOffLine}</dd></div></dl>
    </Disclosure>
    <Disclosure class="settings-engines-fold" label={copy.enginesLastWeekSince(current().counting_since, Date.now())}>
      <ul class="settings-engines-sessions" aria-label={copy.enginesLastWeek}><For each={current().sessions}>{item => <li><span>{labelOf(item.engine)}</span><span>{copy.enginesAgents(item.count)}</span></li>}</For></ul>
    </Disclosure>
  </>}</Show>;
};
