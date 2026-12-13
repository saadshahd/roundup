import { omit } from "solid-js";
import type { JSX } from "@solidjs/web";
import "./flat-tab.styles.css";

export const FlatTab = (props: JSX.HTMLAttributes<HTMLDivElement> & { selected: boolean }) => {
  const rest = omit(props, "selected");

  return <div {...rest} data-flat-tab="" data-selected={props.selected ? "true" : undefined} />;
};

export const FlatAdd = (props: JSX.ButtonHTMLAttributes<HTMLButtonElement>) => <button type="button" {...props} data-flat-add="" />;
