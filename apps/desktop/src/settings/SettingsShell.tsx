import { bindSurface } from "../state/surfaceStack";
import { captureFocus } from "../keys/focus";
import { createSignal, For, onSettled, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { StatusNote } from "../ink/MountedLine";
import { copy } from "./copy";
import "./styles.css";

/** U3764: the centre's settings view, shared by Project settings and App Settings: a title, a close control and named groups. Escape closes it. */
/** ui-sdk keeps a dialog, menu or list in place in the top layer, so its Escape bubbles through the view; that Escape is the layer's own. */
const inLayer = (target: EventTarget | null) => target instanceof Element && target.closest("[popover]") !== null;

export const SettingsShell = (props: { heading: string; hideHeading?: boolean; onClose: () => void; children: JSX.Element }) => {
  const [shell, setShell] = createSignal<HTMLElement>();

  // Opening moves focus into the view, so Escape reaches its handler.
  const initialFocus = captureFocus();
  onSettled(() => { initialFocus(() => shell()?.focus()); });
  bindSurface({ id: "settings", element: shell, open: () => true });

  return (
  <section ref={setShell} tabindex="-1" class="settings-view" aria-label={props.heading} onKeyDown={event => { if (event.key === "Escape" && !event.isComposing && !event.defaultPrevented && !inLayer(event.target)) { event.preventDefault(); props.onClose(); } }}>
    <Show when={!props.hideHeading}><header class="settings-head">
      <h2 class="settings-title">{props.heading}</h2>
      <button data-button="quiet" class="word" type="button" onClick={() => props.onClose()}>{copy.close}</button>
    </header></Show>
    {props.children}
  </section>
  );
};

export const SettingsGroup = (props: { name: string; hideHeading?: boolean; /** A control in the heading's row (U7208g). */ action?: JSX.Element; children: JSX.Element }) => (
  <section class="settings-group">
    {!props.hideHeading && <div class="settings-group-head"><h3 class="settings-group-name">{props.name}</h3>{props.action && <span class="settings-group-action">{props.action}</span>}</div>}
    <div class="settings-rows" role="group" aria-label={props.name}>{props.children}</div>
  </section>
);

type Result = { id: string; page: string; group: string; label: string; description: string; hiddenHint?: boolean };

/** U5243a: one result per matching setting, with its place, its live control and its description. */
export const SettingsResults = (props: { results: Result[]; controls: Record<string, () => JSX.Element> }) => (
  <Show when={props.results.length > 0} fallback={<div class="settings-no-results"><StatusNote text={copy.settingsNoResults} /></div>}>
    <ul class="settings-results settings-rows" aria-label={copy.settingsResults}>
      <For each={props.results}>{result => <li class="settings-result">
        <p class="settings-place">{copy.settingsPlace(result.page, result.group)}</p>
        {props.controls[result.id]?.()}
        <Show when={result.hiddenHint}><p class="settings-hint">{result.description}</p></Show>
      </li>}</For>
    </ul>
  </Show>
);
