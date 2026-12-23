import { makeEventListener } from "@solid-primitives/event-listener";
import { createSignal, createStore, onSettled } from "solid-js";
import { render } from "@solidjs/web";
import { Switch } from "./Switch";
import { runChecks } from "../testing/checks";
import "../tokens.css";
import "../styles.css";
import "../buttons.css";

const u3310Fixture = () => {
  const [checked, setChecked] = createSignal(false);
  const [disabled, setDisabled] = createSignal(false);
  const [requests, setRequests] = createSignal<boolean[]>([]);
  const [commits, setCommits] = createStore({ count: 0 });

  const acknowledge = () => requestAnimationFrame(() => setCommits((state) => { state.count += 1; }));

  for (const name of ["click", "keyup", "focusin"]) makeEventListener(document, name, acknowledge);

  onSettled(() => {
    Object.assign(window, { __checks: runChecks });
    acknowledge();
  });

  return <main data-fixture="switch" data-commit={commits.count} style={{"padding":"var(--space-4)","display":"flex","flex-direction":"column","align-items":"flex-start","gap":"var(--space-3)"}}>
    <button type="button" data-button="quiet">Before</button>
    <Switch checked={checked()} disabled={disabled()} onCheckedChange={value => setRequests(values => [...values, value])}>Auto</Switch>
    <button type="button" data-button="quiet" onClick={() => setChecked(requests().at(-1) ?? checked())}>Acknowledge</button>
    <button type="button" data-button="quiet" onClick={() => setDisabled(value => !value)}>Toggle disabled</button>
    <output aria-label="Requested changes">{JSON.stringify(requests())}</output>
  </main>;
};

render(u3310Fixture, document.getElementById("root")!);
