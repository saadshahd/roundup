import { createEffect, createSignal, For, onCleanup, refresh, Show, untrack } from "solid-js";
import { encode } from "uqr";
import type { PhoneAdd } from "@contracts/phone/PhoneAdd";
import type { PhoneSession } from "@contracts/phone/PhoneSession";
import { RpcError, type App } from "../app/seam";
import type { ConnectedProject } from "../state/connectedProject";
import { createMessageToast } from "../ink/messageToast";
import { BusyButton } from "../ui/BusyButton";
import { Icon } from "../ink/Icon";
import { Switch } from "../ui/Switch";
import { copy } from "./copy";

/** PH2: the code lives until used or this long; the Mac drops it then. */
const CODE_LIFETIME_MS = 1_800_000;

const QrCode = (props: { text: string; label: string }) => {
  const modules = () => encode(props.text, { border: 1 }).data;
  const cells = () => modules().flatMap((row, y) => row.flatMap((dark, x) => dark ? [{ x, y }] : []));

  return <svg class="settings-phone-qr" role="img" aria-label={props.label} viewBox={`0 0 ${modules().length} ${modules().length}`}>
    <For each={cells()}>{cell => <rect x={cell.x} y={cell.y} width={1} height={1} fill="currentColor" />}</For>
  </svg>;
};

/** PH1, PH2: the switch, Add a phone (one code) and the signed-in phones with Sign out. */
export const PhoneSettings = (props: { app: App; project: () => string | null; connectionOf?: ((path: string) => ConnectedProject | undefined) | undefined }) => {
  const calls = () => props.app.forProject(props.project() ?? "");
  const [failure, setFailure] = createSignal<string | null>(null);
  const [changing, setChanging] = createSignal(false);
  const [signingOut, setSigningOut] = createSignal<number | null>(null);
  const [adding, setAdding] = createSignal<{ add: PhoneAdd; step: "scan" | "expired" } | null>(null);
  const [making, setMaking] = createSignal(false);
  let page: HTMLDivElement | undefined;
  let afterSignOut: number | null = null;
  let expiry: ReturnType<typeof setTimeout> | undefined;

  const focusTarget = (name: string) => page?.querySelector<HTMLElement>(`[data-phone-focus="${name}"]`)?.focus();
  const focusAfter = (name: string) => queueMicrotask(() => focusTarget(name));

  const fail = (error: Error) => setFailure(!(error instanceof RpcError) ? copy.phoneAway : error.message.endsWith(copy.phoneCauseEnding) ? error.message : copy.phoneFailed);

  const [state, setState] = createSignal(async () => {
    try { return await calls().rpc("phone.state", null); }
    catch (error) {
      if (!(error instanceof Error)) throw error;

      fail(error);

      return null;
    }
  }, { loadingValue: null });

  const [listed, setListed] = createSignal(false);

  const [phones] = createSignal(async (): Promise<PhoneSession[]> => {
    try {
      const list = await calls().rpc("phone.list", null);

      setListed(true);

      return list;
    }
    catch (error) {
      if (!(error instanceof Error)) throw error;

      setListed(false);
      fail(error);

      return [];
    }
  }, { loadingValue: [] });

  createEffect(phones, list => {
    if (afterSignOut === null) return;

    const index = Math.min(afterSignOut, list.length - 1);

    afterSignOut = null;
    focusTarget(index >= 0 ? `out-${index}` : "list");
  });

  const reload = () => refresh(phones);

  createEffect(() => props.connectionOf?.(props.project() ?? "")?.events, events => events?.subscribe(event => {
    if (event.name === "phone.changed") untrack(reload);
  }));
  onCleanup(() => clearTimeout(expiry));

  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => setFailure(null) });

  const arm = () => {
    clearTimeout(expiry);
    expiry = setTimeout(() => setAdding(current => current && { ...current, step: "expired" }), CODE_LIFETIME_MS);
  };

  const begin = async () => {
    if (making()) return;

    setMaking(true);

    try {
      setAdding({ add: await calls().rpc("phone.add", null), step: "scan" });
      arm();
      focusAfter("done");
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      fail(error);
    } finally { setMaking(false); }
  };

  const close = () => { clearTimeout(expiry); setAdding(null); focusAfter("add"); };

  const toggle = async (on: boolean) => {
    setChanging(true);

    try {
      await calls().rpc("phone.setOn", { on });
      setState({ on });

      if (!on) {
        close();
        refresh(phones);
      }
    } catch (error) {
      if (!(error instanceof Error)) throw error;

      fail(error);
    } finally { setChanging(false); }
  };

  const signOut = async (phone: PhoneSession) => {
    setSigningOut(phone.id);

    try {
      await calls().rpc("phone.signOut", { id: phone.id });
      refresh(phones);
    } catch (error) {
      afterSignOut = null;

      if (!(error instanceof Error)) throw error;

      fail(error);
    } finally { setSigningOut(null); }
  };

  return <div class="settings-phone-page" ref={page}>
    <Show when={state()}>{value => <>
      <Switch checked={value().on} disabled={changing()} description={copy.phoneSwitchHint} onCheckedChange={on => void toggle(on)}>{copy.phoneSwitch}</Switch>
      <Show when={value().on}>
        <Show when={adding()} fallback={<div class="settings-phone-add">
          <BusyButton kind="icon" class="word" data-phone-focus="add" aria-label={copy.phoneAdd} busy={making()} busyLabel={copy.adding} onClick={() => begin()}><Icon name="plus" /></BusyButton>
        </div>}>{current => <section class="settings-phone-add" aria-label={copy.phoneAdd}>
          <Show when={current().step !== "expired"} fallback={<>
            <p class="settings-hint">{copy.phoneExpired}</p>
            <BusyButton kind="quiet" class="word" data-phone-focus="new-code" busy={making()} busyLabel={copy.adding} onClick={() => begin()}>{copy.phoneNewCode}</BusyButton>
          </>}>
            <p class="settings-hint">{copy.phoneScanStep}</p>
            <QrCode text={current().add.sign_in_url} label={copy.phoneCode} />
            <p class="settings-hint">{copy.phoneFirstPhone}</p>
            <p class="settings-phone-fingerprint">{copy.phoneFingerprint(current().add.fingerprint)}</p>
          </Show>
          <button data-button="quiet" class="word" type="button" data-phone-focus="done" onClick={close}>{copy.phoneDone}</button>
        </section>}</Show>
        <ul class="settings-phones settings-rows" aria-label={copy.phonesHeading} tabindex="-1" data-phone-focus="list">
          <For each={phones()}>{(phone, index) => <li class="settings-phone">
            <span class="settings-phone-name">{phone.name}</span>
            <span class="settings-phone-facts">{copy.phoneFacts(phone.open ? copy.phoneOpen(phone.open.name) : copy.phoneNothingOpen, copy.phoneSeen(phone.last_seen_secs))}</span>
            <BusyButton kind="icon" class="word settings-phone-out" data-phone-focus={`out-${index()}`} busy={signingOut() === phone.id} busyLabel={copy.phoneSigningOut} aria-label={copy.phoneSignOutLabel(phone.name)} onClick={() => { afterSignOut = index();

 return signOut(phone); }}><Icon name="log-out" /></BusyButton>
          </li>}</For>
        </ul>
        <Show when={listed() && phones().length === 0}><p class="settings-hint settings-phone-note">{copy.noPhones}</p></Show>
      </Show>
    </>}</Show>
  </div>;
};
