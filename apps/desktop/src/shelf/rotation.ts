import { flush } from "solid-js";
import type { ActivationSource } from "../keys/registry";
import type { DrawerState } from "../drawer/drawer";
import type { ConnectedProject } from "../state/connectedProject";
import type { ShelfFrame } from "./frame";
import { openSelectedRow } from "./openItem";

const BenchSize = { Closed: 0, List: 1, Item: 2, Full: 3 } as const;

type BenchSize = (typeof BenchSize)[keyof typeof BenchSize];

export const isShelfOverlaid = (shelf: HTMLElement | null): boolean => shelf?.closest(".window")?.getAttribute("data-shelf-mode") === "overlay";

export const createBenchRotation = (props: {
  frame: ShelfFrame;
  shelf: () => HTMLElement | null;
  connection?: () => ConnectedProject | Error | undefined;
  toggle: (source: ActivationSource) => void;
}) => {
  const drawer = (): DrawerState | undefined => {
    const connected = props.connection?.();

    return connected && !(connected instanceof Error) ? connected.drawer : undefined;
  };

  const overlay = () => isShelfOverlaid(props.shelf());

  const size = (): BenchSize => {
    const open = drawer();
    const fills = !overlay();

    if (open?.content()) return fills && open.size()?.maximised ? BenchSize.Full : BenchSize.Item;

    if (!props.frame.open()) return BenchSize.Closed;

    return fills && props.frame.maximised() ? BenchSize.Full : BenchSize.List;
  };

  const close = () => {
    drawer()?.close("key");

    if (props.frame.open()) props.toggle("key");

    props.frame.unmaximise();
  };

  const step = (open: DrawerState | undefined) => {
    if (openSelectedRow()) {
      flush();

      if (!overlay() && open?.size()?.maximised) open.size()?.toggle("key");
    } else if (overlay()) close();
    else props.frame.toggleMaximise("key");
  };

  const rotate = () => {
    const open = drawer();
    const current = size();

    if (props.frame.peeking() || current === BenchSize.Closed) props.toggle("key");
    else if (current === BenchSize.Full || current === BenchSize.Item && overlay()) close();
    else if (current === BenchSize.Item) open?.size()?.toggle("key");
    else step(open);
  };

  return { size, rotate };
};
