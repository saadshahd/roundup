import { createMemo, Errored, Loading, refresh, Show, untrack } from "solid-js";
import type { JSX } from "@solidjs/web";
import { copy } from "./copy";
import { BlockedFailure } from "../ink/MountedLine";

type Props<Value> = {
  item: string;
  read: () => Promise<Value>;
  children: (value: Value) => JSX.Element;
};

export const OpenItem = <Value,>(props: Props<Value>) => (
  <Show when={props.item} keyed>{(_item) => <OpenItemBody {...props} />}</Show>
);

const OpenItemBody = <Value,>(props: Props<Value>) => {
  const loaded = createMemo(() => untrack(props.read));

  return (
    <Errored fallback={(error, reset) => {
      const failed = error();

      return <BlockedFailure message={failed instanceof Error ? failed.message : String(failed)} recover={{ run: () => { refresh(loaded); reset(); }, label: copy.tryAgain }} />;
    }}>
      <Loading><Show when={loaded()} keyed>{props.children}</Show></Loading>
    </Errored>
  );
};
