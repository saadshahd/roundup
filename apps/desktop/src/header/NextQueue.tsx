import { createMemo } from "solid-js";
import { NextSlot } from "./NextSlot";
import { modalOpen } from "../keys/registry";
import { nextInQueue, queueOrder, type QueueItem } from "../rail/attention";
import type { ConnectedProject } from "../state/connectedProject";

type Rail = ConnectedProject["rail"];

type Tabs = {
  tabs: () => readonly { project: { path: string; name: string } }[];
  active: () => string | null;
  select: (path: string) => void;
};

type Props = {
  projects: Tabs;
  railOf: (path: string) => Rail | undefined;
  leaveSettings: () => void;
};

const createNextQueue = (props: Props) => {
  const queue = createMemo(() =>
    queueOrder(
      props.projects.tabs().flatMap((tab) => {
        const rail = props.railOf(tab.project.path);

        return rail
          ? [
              {
                path: tab.project.path,
                name: tab.project.name,
                nodes: rail.nodes,
                dismissed: rail.dismissed,
              },
            ]
          : [];
      }),
    ),
  );

  const arrive = (item: QueueItem) => {
    props.leaveSettings();
    props.railOf(item.path)?.select(item.node.id);
    props.projects.select(item.path);
  };

  const goNext = () => {
    if (modalOpen()) return;

    const item = nextInQueue(queue(), {
      path: props.projects.active(),
      id: props.railOf(props.projects.active() ?? "")?.selected() ?? null,
    });

    if (item) arrive(item);
  };

  return { queue, goNext };
};

export const NextQueue = (props: Props) => {
  const next = createNextQueue(props);

  return <NextSlot queue={next.queue()} onNext={next.goNext} />;
};
