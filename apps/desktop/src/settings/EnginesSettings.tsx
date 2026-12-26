import { createMemo, createSignal, untrack, For, onSettled, Show } from "solid-js";
import type { EngineLimit } from "@contracts/engines/EngineLimit";
import type { EngineRow } from "@contracts/engines/EngineRow";
import type { EnginesStatus } from "@contracts/engines/EnginesStatus";
import type { JSX } from "@solidjs/web";
import type { App } from "../app/seam";
import { failureOf } from "../app/failureOf";
import { EngineMark } from "../ink/EngineMark";
import { Icon } from "../ink/Icon";
import { createMessageToast } from "../ink/messageToast";
import { BusyButton } from "../ui/BusyButton";
import { IconButton } from "../ui/IconButton";
import { Progress } from "../ui/Progress";
import { Switch } from "../ui/Switch";
import { Sortable } from "../ui/sortable";
import { copy } from "./copy";

const LOW = 10;

type Shown = EnginesStatus & { at: number };

type Fix = "signIn" | "install";

type Note = { text: string; tone?: "amber" | "red"; counts?: true };

const countOf = (status: Shown, engine: string) => status.sessions.find(item => item.engine === engine)?.count ?? null;

const noteOf = (row: EngineRow, status: Shown): Note => {
  const outs = row.limits.filter(limit => limit.known && limit.out);
  const early = row.limits.find(limit => limit.runs_out_at !== null)?.runs_out_at;

  if (!row.installed) return { text: copy.enginesNotInstalled };

  if (!row.on) return { text: copy.enginesOff };

  if (row.signed_in === false) return { text: copy.enginesSignedOut, tone: "amber" };

  if (row.failed !== null) return { text: copy.enginesFailed(row.failed), tone: "amber" };

  if (row.free) return { text: copy.enginesFree };

  if (outs.length > 0 && outs.length === row.limits.length) return { text: copy.enginesSkipped, tone: "red" };

  if (outs[0]) return { text: copy.enginesGroupOut(outs[0].label), tone: "amber" };

  if (row.reserved) return { text: copy.enginesReserved, tone: "amber" };

  if (early) return { text: copy.enginesRunsOut(early, status.at), tone: "amber" };

  return { text: copy.enginesStarted(countOf(status, row.engine), status.counting_since, status.at), counts: true };
};

const LimitLine = (props: { limit: EngineLimit; row: EngineRow; at: number; reading: boolean }) => {
  const stale = () => props.row.failed !== null && props.limit.known;
  const left = () => !props.limit.known ? "" : props.limit.out ? copy.enginesOut : copy.enginesLeft(props.limit.remaining_pct);

  const when = () => {
    if (!props.limit.known) return props.reading ? copy.enginesReading : props.row.failed !== null || props.row.signed_in === false ? copy.enginesNotKnown : copy.enginesNotRead;

    if (stale() && props.row.read_at !== null) return copy.enginesReadAt(props.row.read_at);

    return props.limit.out ? copy.enginesBack(props.limit.resets_at, props.at) : copy.enginesResets(props.limit.resets_at, props.at);
  };

  const flag = (on: boolean) => on ? "" : undefined;

  return <div class="engine-limit" role="group" aria-label={props.limit.label} data-stale={flag(stale())} data-out={flag(props.limit.known && props.limit.out)} data-low={flag(props.row.on && props.limit.known && !props.limit.out && props.limit.remaining_pct <= LOW)}>
    <span class="engine-limit-name">{props.limit.label}</span>
    <Progress label={props.limit.label} value={props.limit.remaining_pct} max={100} />
    <span class="engine-limit-left">{left()}</span>
    <span class="engine-limit-when">{when()}</span>
  </div>;
};

const Facts = (props: { row: EngineRow; status: Shown; counted: boolean }) => {
  const readable = () => props.row.on && props.row.failed === null && props.row.limits.some(limit => limit.known && !limit.out);

  const pace = () => {
    const early = props.row.limits.find(limit => limit.runs_out_at !== null);

    return early?.runs_out_at ? copy.enginesPaceShort(early.runs_out_at, early.resets_at, props.status.at) : copy.enginesPaceLasts;
  };

  return <dl class="engine-facts">
    <Show when={readable()}><div><dt>{copy.enginesPace}</dt><dd>{pace()}</dd></div></Show>
    <Show when={!props.counted}><div><dt>{copy.enginesStartedHere}</dt><dd>{countOf(props.status, props.row.engine) === null ? copy.enginesNotKnown : copy.enginesStarted(countOf(props.status, props.row.engine), props.status.counting_since, props.status.at)}</dd></div></Show>
    <Show when={props.row.models.length > 0}><div><dt>{copy.enginesModels}</dt><dd>{copy.enginesModelList(props.row.models)}</dd></div></Show>
    <div><dt>{copy.enginesAccount}</dt><dd>{copy.enginesAccountLine(props.row.signed_in, props.row.plan, props.row.free)}</dd></div>
  </dl>;
};

export const EnginesSettings = (props: { app: App; project: string; onLeave: () => void }) => {
  const calls = () => untrack(() => props.app.forProject(props.project));
  const [status, setStatus] = createSignal<Shown | null>(null);
  const [failure, setFailure] = createSignal<string | null>(null);
  const [reading, setReading] = createSignal(false);
  const [open, setOpen] = createSignal<readonly string[]>([]);
  const [moved, setMoved] = createSignal("");

  const take = async (call: () => Promise<EnginesStatus>) => {
    const message = await failureOf(async () => { const answer = await call(); setStatus({ ...answer, at: Math.floor(Date.now() / 1000) }); });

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

  const fix = async (row: EngineRow, kind: Fix) => {
    const { app, onLeave } = untrack(() => ({ app: props.app, onLeave: props.onLeave }));

    const attempt = failureOf(async () => {
      if (kind === "install") return app.openTarget({ kind: "url", url: row.install_url });

      const { terminal_id: id } = await calls().rpc("engines.signIn", { engine: row.engine });
      await calls().rpc("terminal.show", { id });
      onLeave();
    });

    setFailure(await attempt);
  };

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  return <Show when={status()}>{current => {
    const movable = createMemo(() => current().engines.filter(row => !row.free).map(row => row.engine));
    const fixed = createMemo(() => current().engines.filter(row => row.free).map(row => row.engine));

    const rowOf = (engine: string) => {
      const row = current().engines.find(own => own.engine === engine);

      if (!row) throw new Error(`no row for ${engine}`);

      return row;
    };

    const reorder = async (ids: string[], engine: string) => {
      const order = [...ids, ...untrack(fixed)];
      const label = untrack(() => rowOf(engine).label);
      const message = await failureOf(() => calls().rpc("engines.setOrder", { order }));

      if (message !== null) return setFailure(message);

      await take(() => calls().rpc("engines.status", null));
      setMoved(copy.enginesMoved(label, order.indexOf(engine) + 1, order.length));
    };

    const step = (event: KeyboardEvent, engine: string) => {
      const by = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
      const ids = [...movable()], from = ids.indexOf(engine), to = from + by;

      if (!event.altKey || by === 0) return;
      event.preventDefault();

      if (to < 0 || to >= ids.length) return;
      ids.splice(to, 0, ...ids.splice(from, 1));
      void reorder(ids, engine);
    };

    const isNext = (engine: string) => current().pick?.engine === engine;

    const flags = (engine: string) => ({ "data-off": rowOf(engine).on && rowOf(engine).installed ? undefined : "", "data-next": isNext(engine) ? "" : undefined });

    const card = (engine: string, place: () => JSX.Element) => {
      const row = () => rowOf(engine);
      const note = createMemo(() => noteOf(row(), current()));
      const opened = () => open().includes(engine);
      const limits = () => row().installed ? row().limits : [];
      const repair = (): Fix | null => !row().installed ? copy.enginesFix.install : row().on && row().signed_in === false ? copy.enginesFix.signIn : null;
      const toggle = () => setOpen(engines => engines.includes(engine) ? engines.filter(own => own !== engine) : [...engines, engine]);

      return <>
        {place()}
        <span class="engine-logo"><EngineMark engine={engine} /></span>
        <span class="engine-title">
          <span class="engine-name">{row().label}</span>
          <Show when={isNext(engine)}><span class="engine-next">{copy.enginesNextTag}</span></Show>
          <span class="engine-note" data-tone={note().tone}>{note().text}</span>
        </span>
        <span class="engine-actions">
          <Show when={repair()}>{kind => <IconButton aria-label={kind() === "install" ? copy.enginesInstall(row().label) : copy.enginesSignIn(row().label)} onClick={() => void fix(row(), kind())}><Icon name={kind() === "install" ? "download" : "terminal"} /></IconButton>}</Show>
          <Show when={row().installed}><IconButton class="engine-more" aria-expanded={opened() ? "true" : "false"} aria-label={opened() ? copy.enginesLess(row().label) : copy.enginesMore(row().label)} onClick={toggle}><Icon name="down" /></IconButton></Show>
          <Switch checked={row().installed && row().on} disabled={!row().installed} onCheckedChange={on => void turn(engine, on)}><span class="settings-visually-hidden">{copy.enginesSwitch(row().label)}</span></Switch>
        </span>
        <Show when={limits().length > 0}><div class="engine-limits"><For each={limits()}>{limit => <LimitLine limit={limit} row={row()} at={current().at} reading={reading()} />}</For></div></Show>
        <Show when={opened() && row().installed}><Facts counted={note().counts === true} row={row()} status={current()} /></Show>
      </>;
    };

    return <div class="engines-page">
      <header class="engines-next">
        <Show when={current().pick} fallback={<>
          <h3 class="engines-next-title">{copy.enginesNone}</h3>
          <p class="engines-next-why">{current().wait ? copy.enginesWait(current().wait?.label ?? "", current().wait?.back ?? 0, current().at) : current().engines.some(row => row.installed) ? copy.enginesAllOff : copy.enginesNoneInstalled}</p>
        </>}>{pick => <>
          <h3 class="engines-next-title">{copy.enginesStart(pick().label)}</h3>
          <p class="engines-next-why"><span>{copy.enginesWhy(pick(), current().at)}</span><Show when={pick().next}>{next => <span>{copy.enginesTakesOver(next())}</span>}</Show></p>
        </>}</Show>
      </header>
      <section class="engines-order" aria-label={copy.enginesOrder}>
        <div class="engines-order-head">
          <h3 class="settings-group-name">{copy.enginesOrder}</h3>
          <p class="engines-order-hint">{copy.enginesOrderHint}</p>
          <span class="engines-read">{reading() ? copy.enginesReadingNow : copy.enginesRead(current().read_at)}<BusyButton kind="icon" aria-label={copy.enginesReadAgain} busyLabel={copy.enginesReadingNow} busy={reading()} onClick={() => void readAgain()}><Icon name="rotate-cw" /></BusyButton></span>
        </div>
        <div class="settings-rows engines-rows">
          <Sortable.Root plain ids={movable()} onOrderChange={(ids, engine) => reorder(ids, engine)}>
            <For each={movable()}>{(engine, at) => <Sortable.Item id={engine} index={at()}>{sort => <div class="engine-row" role="group" aria-label={rowOf(engine).label} {...flags(engine)} ref={sort.ref}>
              {card(engine, () => <button type="button" class="engine-place" aria-label={copy.enginesMove(rowOf(engine).label)} ref={sort.handleRef} onKeyDown={event => step(event, engine)}><span class="engine-place-number" aria-hidden="true">{at() + 1}</span><span class="engine-place-grip"><Icon name="equal" /></span></button>)}
            </div>}</Sortable.Item>}</For>
          </Sortable.Root>
          <For each={fixed()}>{(engine, at) => <div class="engine-row" role="group" aria-label={rowOf(engine).label} {...flags(engine)}>{card(engine, () => <span class="engine-place"><span class="engine-place-number">{movable().length + at() + 1}</span></span>)}</div>}</For>
        </div>
        <p class="settings-visually-hidden" role="status" aria-live="polite">{moved()}</p>
      </section>
    </div>;
  }}</Show>;
};
