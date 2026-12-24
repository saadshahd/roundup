import "./strip.css";
import { createEffect, createMemo, createSignal, deep, For, Show } from "solid-js";
import type { Accessor } from "solid-js";
import type { LiveServer } from "@contracts/links/LiveServer";
import { Icon } from "../ink/Icon";
import { logFailureAs } from "../app/log";
import { usePadList } from "../pads/padList";
import { isDoor } from "../state/doorNode";
import { resolvedWorkstream } from "../state/railTopology";
import { useConnectedProject } from "../state/connectedProject";
import { Tip } from "../ui/Tip";
import { copy } from "./copy";
import { heldRow, type Held } from "./heldRow";

type Link = { kind: "pad"; name: string; pick: boolean } | { kind: "server"; url: string; name: string };

const NAMED_PX = 80;

const SIDE_PX = 32;

const keyOf = (link: Link) => link.kind === "pad" ? `pad:${link.name}` : `server:${new URL(link.url).port}`;

type Row = { id: string | undefined; links: Held<Link>[]; named: boolean };

const StripLink = (props: { link: Held<Link>; named: boolean; open: () => void }) => {
  const link = () => props.link.item;

  const tip = () => {
    const at = link();

    if (props.link.gone) return at.kind === "pad" ? copy.padRead : copy.serverStopped;

    return at.kind === "pad" ? at.pick ? copy.padPick(at.name) : copy.padMustRead(at.name) : props.named || at.name.startsWith(":") ? at.url : `${at.name}: ${at.url}`;
  };

  return (
    <Tip kind="changing" side="bottom" text={tip()}>
      {trigger => <button {...trigger({ type: "button" as const, onClick: () => { if (!props.link.gone) props.open(); } })} aria-label={link().name} class="strip-link" data-kind={link().kind} data-gone={props.link.gone ? "" : undefined} aria-disabled={props.link.gone ? "true" : undefined}>
        <Icon name={link().kind === "pad" ? "sticky-note" : "server"} />
        <Show when={props.named}><span class="strip-name">{link().name}</span></Show>
      </button>}
    </Tip>
  );
};

export const LinkStrip = (props: { active: () => boolean }) => {
  const { app, rail, padCentre, servers } = useConnectedProject();
  const pads = usePadList();
  const [pointed, setPointed] = createSignal(false);
  const [focused, setFocused] = createSignal(false);

  const agent = createMemo(() => {
    const node = rail.nodes.find(each => each.id === rail.selected());

    return node && isDoor(node) ? node.id : undefined;
  });

  const live = (id: string): Link[] => {
    const workstream = resolvedWorkstream(rail.nodes, id);

    const needed = pads.pads().flatMap(pad => {
      deep(pad);

      return pad.need && workstream !== null && pad.home === workstream ? [{ at: pad.need.at, link: { kind: "pad" as const, name: pad.name, pick: pad.need.kind === "pick" } }] : [];
    }).sort((a, b) => b.at - a.at).map(each => each.link);

    return [...needed, ...servers.read(id).map(({ url, name }: LiveServer) => ({ kind: "server" as const, url, name: name ?? `:${new URL(url).port}` }))];
  };

  const [strip, setStrip] = createSignal<HTMLElement>();
  const [width, setWidth] = createSignal(Infinity);

  createEffect(strip, el => {
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => setWidth(el.parentElement?.clientWidth || Infinity));

    queueMicrotask(() => { if (el.parentElement) observer.observe(el.parentElement); });

    return () => observer.disconnect();
  });

  const row: Accessor<Row> = createMemo<Row>(before => {
    const id = props.active() ? agent() : undefined;

    if (!id) return { id, links: [], named: true };
    const held = before?.id === id && (pointed() || focused());
    const links = heldRow(before?.id === id ? before.links : [], live(id), keyOf, held);

    return { id, links, named: held ? before.named : links.length * NAMED_PX <= width() / 2 - SIDE_PX };
  });

  const open = (link: Link) => {
    if (link.kind === "pad") padCentre.open(link.name);
    else void app.openTarget({ kind: "url", url: link.url }).catch(logFailureAs(copy.openLinkLog, undefined));
  };

  return (
    <Show when={row().links.length > 0}>
      <div ref={setStrip} class="link-strip" role="group" aria-label={copy.region}
        onPointerEnter={() => setPointed(true)} onPointerLeave={() => setPointed(false)}
        onFocusIn={event => setFocused(event.target.matches(":focus-visible"))} onFocusOut={() => setFocused(false)}>
        <For each={row().links} keyed={each => keyOf(each.item)}>{each => <StripLink link={each()} named={row().named} open={() => open(each().item)} />}</For>
      </div>
    </Show>
  );
};
