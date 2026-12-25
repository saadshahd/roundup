import { omit, Show } from "solid-js";
import type { JSX } from "@solidjs/web";
import "../ui/Row.css";

export const ShelfRow = (props: { glyph: JSX.Element; head?: JSX.Element; connections?: JSX.Element; children?: JSX.Element; glyphClass?: string | undefined } & Omit<JSX.HTMLAttributes<HTMLDivElement>, "children">) => {
  const rest = omit(props, "glyph", "head", "connections", "children", "class", "glyphClass");

  return (
    <div {...rest} class={props.class ? `shelf-row row-wash ${props.class}` : "shelf-row row-wash"}>
      {props.head !== undefined ? <div class="shelf-head">{props.head}</div> : null}
      <Show when={props.glyph}>{glyph => <span class={props.glyphClass ? `shelf-glyph ${props.glyphClass}` : "shelf-glyph"}>{glyph()}</span>}</Show>
      <div class="shelf-text">{props.children}</div>
      {props.connections}
    </div>
  );
};
