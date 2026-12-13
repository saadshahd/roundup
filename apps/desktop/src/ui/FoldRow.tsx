import type { JSX } from "@solidjs/web";

const classes = {
  "rail-fold": { content: "rail-fold-content", name: "rail-fold-name" },
  "pad-fold": { content: "pad-fold-content", name: "pad-fold-name" },
} as const;

export const FoldContent = (props: { label: string; glyph?: JSX.Element; stem?: keyof typeof classes }) => (
  <span class={classes[props.stem ?? "rail-fold"].content}>{props.glyph}<span class={classes[props.stem ?? "rail-fold"].name}>{props.label}</span></span>
);
