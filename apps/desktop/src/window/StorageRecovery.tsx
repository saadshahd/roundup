import { createMemo, createSignal, Loading, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import { deleteSavedWork, initializeStorage } from "../state/storage";
import { removeLeftoverScrollback } from "../terminal/scrollback";
import { storageCopy } from "./copy";
import { BlockedFailure, StatusNote } from "../ink/MountedLine";
import "../state/storage.css";

const start = () => initializeStorage().then(result => {
  void removeLeftoverScrollback();

  return result;
});

export const StorageRecovery = (props: { children: JSX.Element }) => {
  const [initialization, setInitialization] = createSignal(start());
  const result = createMemo(initialization);
  const retry = () => setInitialization(start());

  return <Loading on={initialization()} fallback={<div class="storage-failure"><StatusNote text={storageCopy.restoring} /></div>}>
    <Show when={result() === null} fallback={<div class="storage-gate"><div class="storage-gate-content">
      <BlockedFailure message={result()?.message} content={
        <Show when={result()} keyed>{failure => failure.status === "incompatible"
          ? <>{storageCopy.incompatible("")}<code class="storage-gate-folder">{failure.folder}</code></>
          : failure.message}</Show>
      } recover={result()?.status === "failed" ? { run: retry, label: storageCopy.restoreRetry } : { run: () => { deleteSavedWork(); retry(); }, label: storageCopy.deleteSaved }} /></div></div>}>
      {props.children}
    </Show>
  </Loading>;
};
