import type { ComponentProps } from "@solidjs/web";
import { untrack } from "solid-js";
import { App } from "../App";
import { padReadStorage } from "../pads/padRead";

export const RequestedApp = (props: ComponentProps<typeof App>) => {
  // An empty read record keeps the fake Daemon's Pads unread, above the folds; a Project with no record counts them read.
  // SAFETY: only the test fake carries `opened`; the optional chain reads it as absent on any other App.
  const opened = untrack(() => (props.app as { opened?: { project?: { path: string } | null } }).opened?.project);

  if (opened) padReadStorage(opened.path).write({});

  return <App initialShelfOpen {...props} prepareIdle={open => {
  open.showView("workstreams");
  open.showView("terminal-tabs");
  props.prepareIdle?.(open);
}} />
};
