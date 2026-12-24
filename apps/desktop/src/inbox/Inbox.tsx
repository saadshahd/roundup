import { plainFailure } from "../app/refusalCopy";
import { eventListener } from "@solid-primitives/event-listener";
import { lazy, createMemo, createSignal, For, onCleanup, onSettled, Show, untrack } from "solid-js";
import type { UnreadComment } from "@contracts/todo/UnreadComment";
import type { TodoRow } from "@contracts/todo/TodoRow";
import type { Actor } from "@contracts/Actor";
import { copy } from "./copy";
import { holdPlace, scrollingParent } from "../ui/holdPlace";
import { dismissable } from "../ink/recovery";
import { createMessageToast } from "../ink/messageToast";
import { KindGlyph } from "../ink/KindGlyph";
import { queueFocus } from "../keys/focus";
import { LEADER } from "../keys/chords";
import { activationSource, registerKeys } from "../keys/registry";
import { useConnectedProject } from "../state/connectedProject";
import { createReply } from "../state/read";
import { createItemFailures } from "../ink/itemFailures";
import { resumeOutcome } from "./resumeOutcome";
import { createMountedRows, rowKey } from "../ui/RowCollection";
import { CopyButton } from "../ui/CopyButton";
import { InboxRow } from "./InboxRow";
import { rollUp } from "./rollUp";
import type { AgentRow, RowActions } from "./InboxRow";
import { sectionsOf, type CommentThread } from "./rows";
import { nameOf, revealTerminal } from "../bubbles/places";
import { statusText } from "../terminal/programStatus";
import { agentCommentLine } from "../todos/agentCommentLine";
import "./inbox.styles.css";

const TodoHost = lazy(() => import("../todos/TodoDrawer").then(module => ({ default: module.TodoHost })));

const STALE = new Set(["todo.restored", "todo.commented", "todo.commentsRead", "todo.deleted", "todo.updated"]);

const READ_ONLY = new Set(["todo.commented", "todo.commentsRead"]);

const oncePerTick = (run: () => void) => {
  let queued = false;

  return () => {
    if (queued) return;

    queued = true;
    queueMicrotask(() => {
      queued = false;
      run();
    });
  };
};

const threadKey = (thread: CommentThread) => `c:${thread.latest.id}`;

export const createInbox = () => {
  const { app, events, rail } = useConnectedProject();

  const unread = createReply(() => true, () => app.rpc("todo.unread", null));

  const comments = (): readonly UnreadComment[] => unread.reply() ?? [];
    const refresh = oncePerTick(unread.refetch);

  const listed = createReply(() => true, () => app.rpc("todo.list", null));
  const loaded = () => unread.reply() !== undefined && listed.reply() !== undefined;

  const userTodos = (): readonly TodoRow[] => (listed.reply() ?? []).filter(row => !row.done && row.handling === "user" && (row.owner === null || row.owner.kind === "user"));

  const failure = () => unread.error()?.message ?? listed.error()?.message ?? null;

  const relist = oncePerTick(listed.refetch);

  onCleanup(events.subscribe(event => {
    if (STALE.has(event.name)) refresh();

    if (event.name.startsWith("todo.") && !READ_ONLY.has(event.name)) relist();
  }));

  const groups = createMemo(() => sectionsOf(rail.nodes, comments(), rail.dismissed, rail.terminals()));
  const threads = () => groups().flatMap(group => group.threads);

  return { loaded, threads, userTodos, failure, refresh, groups };
};

export const Inbox = (props: { state?: ReturnType<typeof createInbox> }) => {
  const { app, drawer, rail, reducedMotion, project } = useConnectedProject();
  const state = untrack(() => props.state) ?? createInbox();
  const { loaded, threads, userTodos, failure, refresh, groups } = state;
  const [copyFailure, setCopyFailure] = createSignal<string | null>(null);
  const [openKey, setOpenKey] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal<ReadonlySet<string>>(new Set());
  const failures = createItemFailures<string>(() => [...rail.nodes.map((node) => `a:${node.id}`), ...rail.terminals().map((terminal) => `a:terminal:${terminal.id}`)]);
  let alive = true;
  let live = false;
  let seen = new Set<string>();
  let root: HTMLElement | undefined;
  onSettled(() => { live = true; });
  onSettled(() => root ? holdPlace(root, () => scrollingParent(root!)) : undefined);
  onCleanup(() => { alive = false; });

  const model = createMemo((): AgentRow[] => {
    const before = seen;
    seen = new Set();

    return groups().flatMap((group): AgentRow[] => {
      const { node, terminal } = group;

      if (terminal) {
        seen.add(group.id);

        return [{ key: `a:${group.id}`, terminal, arrived: live && !reducedMotion() && !before.has(group.id) }];
      }

      if (!node) return [];
      seen.add(node.id);

      return [{ key: `a:${node.id}`, node, arrived: live && !reducedMotion() && !before.has(node.id) }];
    });
  });

  const slots = createMemo(() => rollUp(groups(), rail.nodes));
  const slotById = createMemo(() => new Map(slots().map(each => [each.id, each])));
  const groupById = createMemo(() => new Map(groups().map(each => [each.id, each])));

  const byKey = createMemo(() => new Map(model().map(each => [each.key, each])));
  const needsCount = () => model().length + threads().length + userTodos().length;

  const authorName = (author: Actor) => author.kind === "agent" ? rail.nodes.find(node => node.id === author.id)?.name ?? copy.anAgent : rail.nameOf(author);
  const threadLine = (thread: CommentThread) => copy.inboxThreadLine(thread.count, agentCommentLine(thread.latest.body));

  const toggle = (key: string) => setOpenKey((current) => current === key ? null : key);

  const content = createMountedRows(() => groups().flatMap(group => [
    ...group.node ? [{ value: `a:${group.node.id}`, label: group.node.name }] : [],
    ...group.terminal ? [{ value: `a:${group.id}`, label: nameOf(group.terminal) }] : [],
    ...group.threads.map(thread => ({ value: threadKey(thread), label: copy.inboxRow(authorName(thread.latest.author), thread.title) })),
  ]).concat(userTodos().map(row => ({ value: `t:${row.id}`, label: row.title }))), {
    onActivate: key => {
      const agent = byKey().get(key);
      const comment = threads().find(thread => threadKey(thread) === key);
      const owned = userTodos().find(row => `t:${row.id}` === key);

      if (owned) drawer.open(() => <TodoHost id={owned.id} />, "key", { kind: "todo", project: project.path });
      else if (agent) toggle(key);
      else if (comment) drawer.open(() => <TodoHost id={comment.todo} />, "key", { kind: "todo", project: project.path });
    },
  });

  const selectedText = () => content.collection().items.filter(row => content.selection.isSelected(row.value)).map(row => {
    const agent = byKey().get(row.value);
    const comment = threads().find(thread => threadKey(thread) === row.value);

    if (row.value.startsWith("t:")) return row.label;

    return [row.label, agent?.terminal ? statusText(agent.terminal.status!) : agent?.node?.status?.label ?? (comment && threadLine(comment))].filter(Boolean).join("\n");
  }).join("\n\n");

  const flag = (key: string, on: boolean) => setBusy((current) => {
    const next = new Set(current);

    if (on) next.add(key);
    else next.delete(key);

    return next;
  });

  const fail = (key: string, message: string | null): void => {
    if (message === null) failures.clear(key);
    else failures.fail(key, message);
  };

  const actions: RowActions = {
    retry: (row) => void (async () => {
      const { node } = row;

      if (!node || busy().has(row.key)) return;

      flag(row.key, true);

      const { message, gone } = await resumeOutcome(app, node.id);

      if (!alive) return;

      flag(row.key, false);

      fail(row.key, message);

      if (message !== null) setOpenKey(row.key);

      if (gone) {
        setOpenKey(current => current === row.key ? null : current);
        await rail.refresh();
      }
    })(),
    open: (row) => {
      drawer.close();

      if (row.terminal) {
        revealTerminal(rail, project.path, row.terminal);
      } else rail.select(row.node.id);
    },
    busy: (row) => busy().has(row.key),
    failure: (row) => failures.failure(row.key) ?? null,
    dismiss: (row) => { fail(row.key, null); content.focus(row.key); },
  };

  registerKeys({ kind: "layer", element: () => root, active: () => !content.selection.isEmpty() || openKey() !== null, modal: false }, [{
    chords: ["Escape"],
    run: () => {
      if (!content.selection.isEmpty()) {
        content.selection.clear();

        return;
      }

      const key = openKey();

      setOpenKey(null);

      if (key !== null) content.focus(key);
    },
  }]);

  const agentRow = (id: string, rolled = false) => <Show when={byKey().get("a:" + id)}>{(row) => {
    const key = untrack(row).key;
    const head = content.track(key);

    return <InboxRow rolled={rolled} row={row()} open={openKey() === row().key} toggle={() => toggle(row().key)} actions={actions} selected={content.selection.isSelected(row().key)} head={head} />;
  }}</Show>;

  const commentRow = (thread: CommentThread) => {
    const key = threadKey(thread);
    const head = content.track(key);

    return <li class="inbox-item"><button type="button" data-button="quiet" class="inbox-row inbox-comment" data-comment={thread.latest.id} data-overview-item={key}
      ref={head} data-selected={String(content.selection.isSelected(key))}
      onClick={event => drawer.open(() => <TodoHost id={thread.todo} />, activationSource(event), { kind: "todo", project: project.path })}>
      <KindGlyph kind="needs-you" /><span class="inbox-row-name">{copy.inboxRow(authorName(thread.latest.author), thread.title)}</span>
      <span class="inbox-row-line">{threadLine(thread)}</span>
    </button></li>;
  };

  const userTodoRow = (row: TodoRow) => {
    const head = content.track(`t:${row.id}`);

    return <li class="inbox-item"><button type="button" data-button="quiet" class="inbox-row inbox-comment" data-todo={row.id} data-overview-item={`t:${row.id}`}
      ref={head} data-selected={String(content.selection.isSelected(`t:${row.id}`))}
      onClick={event => drawer.open(() => <TodoHost id={row.id} />, activationSource(event), { kind: "todo", project: project.path })}>
      <KindGlyph kind="needs-you" /><span class="inbox-row-name">{row.title}</span>
    </button></li>;
  };

  const loadFailure = dismissable(failure);

  createMessageToast({ started: true, get message() { return copyFailure() ?? loadFailure.message(); }, dismiss: () => { if (copyFailure()) setCopyFailure(null); else loadFailure.dismiss(); }, get recover() { return !copyFailure() && loadFailure.message() ? { run: () => refresh(), label: copy.inboxRetry } : undefined; } });

  return <section class="inbox" aria-label={copy.needsYou} ref={[element => { root = element; }, eventListener(["click", content.click, { capture: true }]), eventListener(["keydown", rowKey, { capture: true }])]} tabindex={-1}>
    <Show when={selectedText() !== ""}><div class="inbox-title"><CopyButton app={app} class="word inbox-copy" text={selectedText()} onSuccess={() => setCopyFailure(null)} onFailure={error => setCopyFailure(copy.copyDraftFailure(plainFailure(error)))}>{copy.copy}</CopyButton></div></Show>
    <p class="inbox-count" aria-live="polite" aria-atomic="true" data-empty={String(needsCount() === 0)}>{needsCount() > 0 ? copy.needYou(needsCount()) : ""}</p>
    <Show when={loaded() && needsCount() === 0 && !failure() && !copyFailure()}><p class="overview-quiet">{copy.inboxEmpty}</p></Show>
    <For each={slots().map(each => each.id)}>{id => <Show when={slotById().get(id)?.roll} fallback={<div class="inbox-group" data-agent={id}><ul class="inbox-list">
      {agentRow(id)}
      <For each={groupById().get(id)?.threads ?? []}>{commentRow}</For>
    </ul></div>}>{ids => <div class="inbox-group" data-rollup={slotById().get(id)?.workstream} role="group" aria-labelledby={`rollup-${id}`}><p id={`rollup-${id}`} class="inbox-group-head">{slotById().get(id)?.name}</p><ul class="inbox-list">
      <For each={ids()}>{member => <>{agentRow(member, true)}<For each={groupById().get(member)?.threads ?? []}>{commentRow}</For></>}</For>
    </ul></div>}</Show>}</For>
    <Show when={userTodos().length > 0}><div class="inbox-group" data-todos><ul class="inbox-list"><For each={userTodos()}>{userTodoRow}</For></ul></div></Show>
  </section>;
};

export const InboxKey = () => {
  const { drawer, rail, showView } = useConnectedProject();

  registerKeys({ kind: "leader" }, [{ action: LEADER["leader.inbox"], capture: () => ({ available: () => true, invoke: () => { drawer.close(); showView(null); rail.select(null); showView("attention"); queueFocus(() => document.querySelector<HTMLElement>('.made-heading button')?.focus()); } }) }]);

  return null;
};
