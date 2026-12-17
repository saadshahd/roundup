import { createMemo, Show } from "solid-js";
import { Portal, type JSX } from "@solidjs/web";

export const Dock = (dock: { mount: HTMLElement | undefined; children?: JSX.Element }) => {
  const mount = createMemo(() => dock.mount);

  return <Show when={mount()} fallback={dock.children}>{target => <Portal mount={target()}>{dock.children}</Portal>}</Show>;
};
