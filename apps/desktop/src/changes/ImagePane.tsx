import { createEffect, createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import { copy } from "./copy";
import { sizeText } from "../resources/format";
import { sizeChange, type Picture, type Side } from "./images";

const blobUrl = (picture: Picture): string => {
  const bytes = Uint8Array.from(atob(picture.data ?? ""), char => char.charCodeAt(0));

  return URL.createObjectURL(new Blob([bytes], { type: picture.mime }));
};

type Size = [number, number] | undefined;

const decodeSize = (url: string, answer: (size: Size) => void): (() => void) => {
  const probe = new Image();

  probe.onload = () => answer([probe.naturalWidth, probe.naturalHeight]);
  probe.onerror = () => answer(undefined);
  probe.src = url;

  return () => { probe.onload = null; probe.onerror = null; };
};

const Version = (props: Side & { url: string; size: Size }) => <figure class="image-version">
  <figcaption>{props.label}</figcaption>
  <Show when={props.size} fallback={<p class="image-failed">{copy.withSizes(copy.imageFailed, sizeText(props.picture.size))}</p>}>
    {size => <img src={props.url} alt={props.label} width={size()[0]} height={size()[1]} />}
  </Show>
</figure>;

export const ImagePane = (props: { sides: Side[] }) => {
  const [sizes, setSizes] = createSignal<Record<string, Size> | null>(null);

  const urls = createMemo(() => {
    const made = props.sides.map(each => ({ ...each, url: blobUrl(each.picture) }));

    onCleanup(() => made.forEach(({ url }) => URL.revokeObjectURL(url)));

    return made;
  });

  createEffect(urls, list => {
    const found: Record<string, Size> = {};
    let waiting = list.length;

    const stops = list.map(({ url, side }) => decodeSize(url, size => {
      found[side] = size;
      waiting -= 1;

      if (waiting === 0) setSizes(found);
    }));

    return () => stops.forEach(stop => stop());
  });

  const note = () => {
    const read = sizes();

    return read ? sizeChange(props.sides.map(({ picture }) => picture.size), props.sides.map(({ side }) => read[side])) : "";
  };

  return <div class="image-pane">
    <Show when={sizes()}>{read => <For each={props.sides}>{(each, index) => <Version {...each} url={urls()[index()]?.url ?? ""} size={read()[each.side]} />}</For>}</Show>
    <p class="image-note">{note()}</p>
  </div>;
};
