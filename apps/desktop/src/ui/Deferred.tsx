import { affects, createMemo, Errored, isPending, Loading, refresh, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import "./deferred.css";
import { copy } from "./copy";
import { BlockedFailure } from "../ink/MountedLine";
import { StateMark } from "../ink/StateMark";
import { SettingsGroup, SettingsShell } from "../settings/SettingsShell";

export const Deferred = <T,>(props: { load: () => Promise<T>; label: string; onClose?: () => void; children: (value: T) => JSX.Element }) => {
  const loaded = createMemo(() => props.load());

  const fallback = (content: JSX.Element) => props.onClose
    ? <SettingsShell heading={props.label} onClose={props.onClose}><SettingsGroup hideHeading name={props.label}>{content}</SettingsGroup></SettingsShell>
    : content;

  const slot = (content: JSX.Element) => props.onClose ? <div class="deferred-panel">{content}</div> : content;

  const loading = () => <div class="mounted-line"><StateMark busy text={copy.surfaceLoading(props.label)} /><Show when={props.onClose}><button data-button="quiet" type="button" onClick={() => props.onClose?.()}>{copy.close}</button></Show></div>;

  return <Errored fallback={(_error, reset) => fallback(<Show when={!isPending(loaded)} fallback={loading()}><BlockedFailure message={copy.surfaceLoadFailed(props.label)} recover={{ run: () => { affects(loaded); void refresh(loaded); reset(); } }} /></Show>)}>
    {slot(<Loading fallback={loading()}>
      <Show when={loaded()} keyed>{value => props.children(value)}</Show>
    </Loading>)}
  </Errored>;
};
