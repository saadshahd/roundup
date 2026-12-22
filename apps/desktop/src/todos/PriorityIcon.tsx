import type { TodoRow } from "@contracts/todo/TodoRow";
import { Icon } from "../ink/Icon";

const icons = {
  unset: "minus", low: "arrow-down", medium: "equal", high: "arrow-up", urgent: "chevrons-up",
} as const;

export const PriorityIcon = (props: { priority: TodoRow["priority"] }) => {
  const level = () => props.priority ?? "unset";

  return <span class={["priority-icon", `priority-${level()}`]} data-icon={icons[level()]}><Icon name={icons[level()]} /></span>;
};
