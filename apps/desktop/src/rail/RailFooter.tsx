import { Disclosure } from "../ui/Disclosure";
import { KindGlyph } from "../ink/KindGlyph";
import { createSignal, For, Show } from "solid-js";
import { dismissable, type Dismissible } from "../ink/recovery";
import { missingCoreContent } from "../ink/MissingCore";
import { createMessageToast } from "../ink/messageToast";
import { StateMark } from "../ink/StateMark";
import { Icon } from "../ink/Icon";
import { KIND_ICON } from "../ink/kindIcon";
import { KeyChip } from "../keys/KeyChip";
import { ariaChord, CHORDS } from "../keys/chords";
import { activationSource } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { copy } from "./copy";
import { OverloadNotice } from "./OverloadNotice";
import { RefusedLine } from "./RefusedLine";
import { plainFailure } from "../app/refusalCopy";
import { Menu } from "../ui/Menu";
import Check from "@lucide/solid/icons/check";
import { appSettings } from "../settings/preferences";
import { armStartEngine } from "../settings/startEngine";
import { AUTOMATIC, EngineMark } from "../ink/EngineMark";

export const RailFooter = (props: {
  modesMount: (element: HTMLElement) => void;
  modes: boolean;
  laterMount: (element: HTMLElement) => void;
  later: boolean;
  asking: () => boolean;
  canSpawn: () => boolean;
  startAgent: (machine: string) => void;
  createWorkstream: () => void;
  openCreateMode: () => void;
  openAdopt: () => void;
  openShareLink: () => void;
}) => {
  const { app, project, rail, held, machines, drafts } = useConnectedProject();
  const failure = rail.commandFailure;
  const storageLine = dismissable(() => rail.storageFailure());
  const draftLine = dismissable(() => drafts.problem()?.destination?.surface.startsWith("rail-") ? copy.railDraftRetention(project.name, drafts.problem()!.destination?.surface ?? "rail", drafts.problem()!.operation) : null);

  const line = (): { message: string | null; notice?: boolean | undefined; details?: string | null } & Dismissible => {
    const command = failure.surface() === "rail" ? failure.message() : null;

    if (command) {
      const retry = failure.retry();

      if (failure.restartsCore()) {
        const restart = () => void app.rpc("terminal.restartCore", null).then(() => failure.clear(), (error: Error) => failure.show(plainFailure(error), null));

        return { message: command, details: null, dismiss: failure.clear, recover: { run: restart, label: copy.restartCore } };
      }

      return { message: command, notice: failure.notice(), details: failure.details(), dismiss: failure.clear, recover: retry ? { run: () => retry() } : undefined };
    }

    if (storageLine.message()) return { message: storageLine.message() || null, dismiss: storageLine.dismiss };

    if (rail.unsavedDismissal() !== null) return { message: copy.dismissalUnsaved(rail.unsavedDismissal()!), dismiss: () => rail.clearUnsavedDismissal(), recover: { run: () => rail.retryDismissal() } };

    return { message: draftLine.message() || null, dismiss: draftLine.dismiss, recover: { run: () => { void drafts.retry(); }, label: copy.railDraftRetry } };
  };

  const newAgentFailure = () => failure.message()?.startsWith(`${copy.newAgent}: `) ? <span>{failure.message()!.slice(0, copy.newAgent.length + 2)}<span>{failure.message()!.slice(copy.newAgent.length + 2)}</span></span> : undefined;

  createMessageToast({
    started: true,
    class: "rail-command-notice",
    get message() { return line().message; },
    get content() { return newAgentFailure() ?? missingCoreContent(failure.message()); },
    get notice() { return line().notice; },
    get details() { return line().details; },
    dismiss: () => line().dismiss(),
    get recover() { return line().recover; },
  });

  let footer: HTMLDivElement | undefined;
  const [open, setOpen] = createSignal(false);
  const [pointer, setPointer] = createSignal(false);

  const choices = [
    { kind: "agent", name: "agent.new" as const, label: copy.addAgentWord.trim(), run: () => props.startAgent(machine()) },
    { kind: "workstream", name: "workstream.new" as const, label: copy.addWorkstreamWord.trim(), run: () => props.createWorkstream() },
    { kind: "mode", name: "mode.new" as const, label: copy.modeWord, run: () => props.openCreateMode() },
  ] as const;

  const [offers, setOffers] = createSignal<readonly { id: string; label: string }[]>([]);
  const [missing, setMissing] = createSignal<ReadonlySet<string>>(new Set());
  const [engine, setEngine] = createSignal("");
  const [machine, setMachine] = createSignal("");
  const binaries = [{ label: /^claude/i, read: () => app.claudeBinary() }, { label: /^opencode/i, read: () => app.opencodeBinary() }];
  const startMethod = { agent: "agent.spawn", workstream: "rail.startDoor", mode: "agent.restartMode" } as const;

  const readOffers = async () => {
    const list = await app.rpc("models.list", null).catch(() => null);
    const status = await app.rpc("engines.status", null).catch(() => null);
    const off = new Set(status?.engines.filter(row => !row.on).map(row => row.engine));
    const engines = (list?.engines ?? []).filter(({ id }) => id !== "auto" && !off.has(id));

    setOffers(engines);

    const absent = await Promise.all(engines.map(async ({ id, label }) => {
      const found = await binaries.find(binary => binary.label.test(label))?.read().catch(() => true);

      return found === null ? id : null;
    }));

    setMissing(new Set(absent.filter(id => id !== null)));
  };

  const adoptValue = "adopt-worktree";
  const shareLinkValue = "open-share-link";

  return (
      <div class="rail-footer" ref={element => { footer = element; }}>
        <Show when={held.rows().length}><Disclosure label={copy.held(held.rows().length)}>
          <For each={held.rows()}>{row => <button type="button" data-button="quiet" class="held-row" onClick={() => {
            if (!rail.nodes.some(node => node.id === row.agent)) return held.acknowledge(row.agent);

            rail.select(row.agent, "open");
          }}><KindGlyph kind={row.kind} /><span class="held-content"><span>{row.name}</span><span class="held-line">{row.line}</span></span><time datetime={new Date(row.at).toISOString()}>{copy.time(row.at)}</time></button>}</For>
        </Disclosure></Show>
        <RefusedLine />
        <div class="rail-modes-mount rail-tree app-tree" role={props.modes ? "tree" : undefined} aria-label={props.modes ? copy.modesHead : undefined} ref={props.modesMount} />
        <div class="rail-later-mount rail-tree app-tree" role={props.later ? "tree" : undefined} aria-label={props.later ? copy.laterHead : undefined} ref={props.laterMount} />
        <div class="rail-actions">
          <Menu.Root open={open()} onOpenChange={details => {
            if (details.open && !props.canSpawn()) return;

            if (details.open) { setEngine(appSettings().engine); setMachine(""); void readOffers(); }

            setOpen(details.open);
          }} onAction={value => {
            if (!props.canSpawn()) return;

            if (value === adoptValue) return props.openAdopt();

            if (value === shareLinkValue) return props.openShareLink();

            const choice = choices.find(each => each.kind === value);

            armStartEngine(choice ? startMethod[choice.kind] : null, engine());
            choice?.run();
          }}>
            <Menu.Trigger onPointerDown={() => setPointer(true)} onKeyDown={() => setPointer(false)} onClick={event => setPointer(activationSource(event) === "pointer")} data-button="add" aria-label={copy.create} aria-disabled={props.canSpawn() ? undefined : "true"}><Icon name="plus" /></Menu.Trigger>
            <Menu.Content side="top" align="start" anchor={failure.surface() === "rail" && failure.retry() && footer ? footer : null} aria-label={copy.create} class="rail-create-menu" data-pointer={pointer() ? "true" : undefined}>
              <For each={choices}>{choice => {
                const chord = () => CHORDS[choice.name];

                return <Menu.Item value={choice.kind} disabled={!props.canSpawn()} aria-keyshortcuts={ariaChord(chord())}><Icon name={KIND_ICON[choice.kind]} />{choice.label}<KeyChip keys={chord().keys} /></Menu.Item>;
              }}</For>
              <Menu.Item value={adoptValue} disabled={!props.canSpawn()}><Icon name={KIND_ICON.agent} />{copy.adoptWord}</Menu.Item>
              <Menu.Item value={shareLinkValue} disabled={!props.canSpawn()}><Icon name={KIND_ICON.agent} />{copy.openShareLink}</Menu.Item>
              <Show when={offers().length >= 2}>
                <Menu.Separator />
                <Menu.RadioGroup name="engine" aria-label={copy.engine} value={engine()} onValueChange={setEngine}>
                  <Menu.GroupLabel>{copy.engine}</Menu.GroupLabel>
                  <For each={[{ id: AUTOMATIC, label: copy.engineDefault }, ...offers()]}>{offer => <Menu.RadioItem value={offer.id}>
                    <Menu.ItemIndicator><Check class="icon" aria-hidden="true" /></Menu.ItemIndicator><span class="rail-engine-mark"><EngineMark engine={offer.id} /></span><span class="rail-engine-label">{offer.label}</span><Show when={missing().has(offer.id)}><span class="rail-engine-state">{copy.engineUnavailable}</span></Show>
                  </Menu.RadioItem>}</For>
                </Menu.RadioGroup>
              </Show>
              <Show when={machines.names().length > 0}>
                <Menu.Separator />
                <Menu.RadioGroup name="machine" aria-label={copy.startMachine} value={machine()} onValueChange={setMachine}>
                  <Menu.GroupLabel>{copy.startMachine}</Menu.GroupLabel>
                  <For each={[{ id: "", label: copy.thisMac }, ...machines.names().map(name => ({ id: name, label: name }))]}>{choice => <Menu.RadioItem value={choice.id}>
                    <Menu.ItemIndicator><Check class="icon" aria-hidden="true" /></Menu.ItemIndicator><span class="rail-engine-label">{choice.label}</span>
                  </Menu.RadioItem>}</For>
                </Menu.RadioGroup>
              </Show>
            </Menu.Content>
          </Menu.Root>
          <StateMark text={props.asking() ? copy.askingTheDoor : drafts.list().some(entry => entry.destination.surface.startsWith("rail-") && entry.status === "unknown") ? copy.railDraftUnknown(project.name) : null} />
          <OverloadNotice side="top" after={() => footer?.querySelector<HTMLElement>('.rail-actions [data-button="add"]')} />
        </div>
      </div>
  );
};
