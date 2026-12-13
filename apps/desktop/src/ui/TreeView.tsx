import { For, Show } from "solid-js";
import type { RenderProp } from "@ui-sdk/solid/primitive";
import { Tree, type TreeMode, type TreeProps } from "@ui-sdk/solid/tree";
import "./Tree.css";
import "./Row.css";

type AppTreeProps<Mode extends TreeMode> = Omit<TreeProps<Mode>, "class"> & {
  class?: string;
};

/** The App's tree: the SDK's, drawn with the App's rows. */
export const AppTree = <Mode extends TreeMode = "single">(
  props: AppTreeProps<Mode>,
) => <Tree<Mode> {...props} class={`app-tree ${props.class ?? ""}`} />;

/** A tree item that owns its Tab stop (U31) instead of taking the tree's roving one. */
export const tabStop = (stop: () => boolean) => (item: Parameters<RenderProp>[0]) => <div {...item} tabindex={stop() ? 0 : -1} />;

export const trailWith = (trail: number, level: number, runs: boolean): number => runs ? trail | 1 << level : trail;

/** U402: the dashed trunks and the elbow of a row at `depth`. bit `k` of `trail` tells whether the trunk at level `k` runs on below the row; bit `depth - 1` is the row's own branch, which stops at its elbow when it is false. A `stem` drops from the row's own mark to its children. */
export const Trunks = (props: {
  depth: number;
  trail: number;
  stem: boolean;
}) => (
  <>
    <For each={Array.from({ length: Math.max(props.depth - 1, 0) }, (_, level) => level).filter(level => (props.trail >> level & 1) === 1)}>
      {(level) => (
        <span
          class="tree-pass"
          aria-hidden="true"
          style={{ "--level": level }}
        />
      )}
    </For>
    <Show when={props.depth > 0}>
      <span
        class="tree-branch"
        aria-hidden="true"
        data-last={(props.trail >> props.depth - 1 & 1) === 1 ? undefined : "true"}
        style={{ "--level": props.depth - 1 }}
      />
    </Show>
    <Show when={props.stem}>
      <span
        class="tree-stem"
        aria-hidden="true"
        style={{ "--level": props.depth }}
      />
    </Show>
  </>
);
