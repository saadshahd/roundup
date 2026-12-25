import { flush, For } from "solid-js";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { appSettings, type QuestionKey } from "./preferences";
import { askAgain } from "./warnings";

const focusAfter = (view: Element | null, index: number) => {
  const left = view?.querySelectorAll<HTMLElement>(".settings-ask-again button") ?? [];

  (left[index] ?? left[left.length - 1] ?? view?.querySelector<HTMLElement>("[role=tab][aria-selected=true]") ?? view?.querySelector<HTMLElement>("input"))?.focus();
};

export const AskAgain = (props: { onFailure: (failure: string | null) => void }) => {
  const press = async (key: QuestionKey, button: Element) => {
    const view = button.closest(".settings-view");
    const index = [...view?.querySelectorAll(".settings-ask-again button") ?? []].indexOf(button);
    const failure = await askAgain(key);

    props.onFailure(failure);

    if (failure !== null) return;

    flush();
    focusAfter(view, index);
  };

  return <For each={appSettings().suppressed}>{key => <div class="settings-field settings-ask-again">
    <span class="settings-field-caption">{copy.askAgainActions[key]}</span>
    <BusyButton kind="quiet" class="word" aria-label={copy.askAgainName(copy.askAgainActions[key])} busyLabel={copy.saving} onClick={event => press(key, event.currentTarget)}>{copy.askAgain}</BusyButton>
  </div>}</For>;
};
