import type { ComponentProps } from "@solidjs/web";
import type { Icon } from "./Icon";

type IconName = ComponentProps<typeof Icon>["name"];

export const KIND_ICON = { workstream: "messages", mode: "workflow", agent: "bot" } as const satisfies Record<string, IconName>;
