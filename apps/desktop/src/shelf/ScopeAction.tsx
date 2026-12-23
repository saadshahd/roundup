import { Show, useContext } from "solid-js";
import { type JSX, Portal } from "@solidjs/web";
import { useTabsContext } from "../ui/Tabs";
import { ShelfActions } from "./BulkDelete";

export const ScopeAction = (props: { tab: string; children: JSX.Element }) => {
  const host = useContext(ShelfActions);

  return <Show when={host} fallback={props.children}>{found => {
    const tabs = useTabsContext();

    return <Show when={found().scope()}>
      {(mount) => <Portal mount={mount()}><div class="shelf-scope-host"><span class="shelf-scope-action" hidden={tabs().value !== props.tab}>{props.children}</span></div></Portal>}
    </Show>;
  }}</Show>;
};
