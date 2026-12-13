import { plainFailure } from "../app/refusalCopy";
import { isDoor } from "../state/doorNode";
import { applying } from "../app/pending";
import { captureFocus } from "../keys/focus";
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack, createStore, reconcile } from "solid-js";
import { holdingPlace, scrollingParent } from "../ui/holdPlace";
import type { Change } from "@contracts/todo/Change";
import { createTodoHistory } from "./TodoHistory";
import { createReply } from "../state/read";
import type { Comment } from "@contracts/todo/Comment";
import { copy } from "./copy";
import { BusyButton } from "../ui/BusyButton";
import { CopyButton } from "../ui/CopyButton";
import { IconButton } from "../ui/IconButton";
import { contextMenu } from "../ui/contextMenu";
import { createRowMenu } from "../ui/rowMenu";
import { writeText } from "../app/clipboard";
import { createMessageToast } from "../ink/messageToast";
import { Icon } from "../ink/Icon";
import { KindGlyph } from "../ink/KindGlyph";
import { FailureLine, shownKind } from "../ink/FailureLine";
import { Collapsible } from "../ui/Collapsible";
import { Markdown } from "../plain/Markdown";
import { agentCommentLine } from "./agentCommentLine";
import { useConnectedProject } from "../state/connectedProject";
import { doesClearTodoFailure, failureOf } from "../app/failureOf";
import { commentSchema, createSavedFailure, sentFailure } from "./EditableText";
import { createDraftField } from "../state/draftField";
import { rowButtonOf, triage } from "./triage";
import { TodoQuestion } from "./TodoQuestion";
import { Mentions } from "../ui/Mentions";
import { isSlashRow, SlashRowView } from "../ui/SlashRow";
import { createSessionCommands, todoSession } from "../state/sessionCommands";
import { createSlashField } from "../ask/slashField";

// Rows are keyed by id so fold state, focus and fade survive an arrival.
const byId = "id";


/** The thread, oldest first, with a field to add to it. Opening reads it and marks it read once; a comment that arrives while it is open is read the same way. */
export const TodoComments = (props: { id: number; onSent?: ((focus: ReturnType<typeof captureFocus>) => void) | undefined; saved?: () => number; onSaved?: () => void; onCapture?: (change: Change | undefined) => void }) => {
  const { app, events, rail, drawer, drafts, now } = useConnectedProject();
  // Keyed by id so a refresh keeps each comment's row, fold state and focus (U3776).
  const [thread, setThread] = createStore<Comment[]>([]);
  const content = untrack(drawer.content);
  const [sendFailure, setSendFailure] = createSavedFailure(() => props.saved?.() ?? 0);
  // The Drawer keys its body by id, so the thread's destination never changes.
  const destination = untrack(() => ({ surface: "todos", object: String(props.id), recipient: "comment" }));
  const draft = createDraftField(drafts, destination, commentSchema);

  const text = () => {
    const kept = draft.value();

    return kept.success ? kept.output.text : "";
  };

  createEffect(() => destination, target => drafts.editor(target));
  const [expanded, setExpanded] = createSignal(false);

  // Opening reads the thread and marks it read; a failed mark rides with the thread it belongs to.
  // A read asked for again replaces the one in flight; `refetch` would let it stand.
  const [reads, setReads] = createSignal({});
  const refetch = () => setReads({});

  const comments = createReply(() => ({ id: props.id, read: reads() }), async ({ id }) => {
    let list: Comment[] | undefined;
    const reading = await failureOf(async () => { list = await app.rpc("todo.comments", { id }); });
    const marking = list?.some(comment => !comment.read) ? await failureOf(() => app.rpc("todo.markCommentsRead", { id })) : null;

    return { list, failure: reading ?? marking };
  });

  const loaded = comments.reply;
  const [dismissed, dismiss] = createSignal<unknown>(null);
  const failure = () => loaded() === dismissed() ? null : loaded()?.failure ?? null;

  const [historyExpanded, setHistoryExpanded] = createSignal(false);

  type Entry = { key: string; at: number; seq: number; comment: Comment };

  let cutoff: Entry | undefined;
  let initialized = false;

  const history = createTodoHistory({ get id() { return props.id; }, get saved() { return props.saved; }, onCapture: props.onCapture,
    exposed: historyExpanded });

  const compare = (a: Entry, b: Entry) => a.at - b.at || a.seq - b.seq;

  const entries = createMemo<Entry[]>((previous) => {
    const all: Entry[] = thread.map(comment => ({ key: `c${comment.id}`, at: comment.created_at, seq: comment.id, comment }));

    all.sort(compare);

    if (!initialized && all.length > 0 && loaded() !== undefined) {
      // Anchor the oldest exposed entry: recovery may insert entries on either side.
      cutoff = all.length > 20 ? all[all.length - 20] : undefined;
      initialized = true;
    }

    return all.map(entry => previous?.find(prior => prior.key === entry.key) ?? entry);
  });

  const older = createMemo(() => entries().filter(entry => cutoff && compare(entry, cutoff) < 0));
  const recent = createMemo(() => entries().filter(entry => !cutoff || compare(entry, cutoff) >= 0));
  const [sending, setSending] = createSignal(false);
  // U3776: the comments shown once the Drawer has read them; later arrivals are announced once.
  const [announcement, setAnnouncement] = createSignal("");
  let shown: Set<number> | null = null;
  let field: HTMLTextAreaElement | undefined;

  // The line the thread shows, never a closed fold's source; it stays until the next arrival replaces it.
  const spoken = (comment: Comment) => comment.author.kind === "agent" ? agentCommentLine(comment.body) : comment.body;

  // The store follows the thread the resource holds; a comment not shown before is announced once.
  createEffect(() => loaded()?.list, list => {
    if (!list) return;
    const arrived = shown === null ? [] : list.filter(comment => !shown!.has(comment.id));
    shown = new Set(list.map(comment => comment.id));

    if (arrived.length > 0) setAnnouncement(untrack(() => arrived.map(comment => `${author(comment)}: ${spoken(comment)}`).join("\n")));
    setThread(draft => { reconcile(list, byId)(draft); });
  });

  onCleanup(events.subscribe(event => {
    if (doesClearTodoFailure(event, props.id)) setSendFailure(null);

    if (event.name === "todo.commented" && event.data.id === props.id) void refetch();
  }));

  // U3753: `c` on a triage row asks for this Todo's field.
  // The field exists once this runs: an effect's compute runs before the template below has set it.
  createEffect(() => triage.commentFor() === props.id, ask => {
    if (ask && field) {
      triage.focusComment(() => field?.focus());
      triage.askComment(null);
    }
  });

  const author = (comment: Comment) => comment.author.kind === "user" ? copy.me : rail.nodes.find((node) => node.id === comment.author.id)?.name ?? comment.author.id;
  const glyphOf = (comment: Comment) => comment.author.kind === "agent" ? rail.nodes.filter(isDoor).find((node) => node.id === comment.author.id) : undefined;

  // HU5, HU6: while a question is open, a sent comment and a choice answer it.
  const open = () => thread.find(comment => comment.question?.open === true);
  // HU36: while hum asks, `/` lists the commands and skills of the session this answer goes to.
  const commands = createSessionCommands({ app }, todoSession({ rail }, () => open() ? props.id : null), copy.commentCommandSource);
  const slash = createSlashField({ text, rows: () => open() ? commands() : null, field: () => field, write: (next, caret) => { draft.keep({ text: next }, { start: caret, end: caret, direction: "none" }); } });

  const answerOf = (comment: Comment) => entries().map(entry => entry.comment).find(later => later.id > comment.id && later.author.kind === "user")?.body;

  const answer = async (reply: { choice: string } | { text: string }) => {
    const focus = captureFocus();
    const id = props.id;
    setSending(true);
    const sent = await applying(() => app.rpc("todo.answer", { id, ...reply }));
    setSending(false);

    if (drawer.content() !== content || sent.kind === "pending") return;

    const message = sent.kind === "applied" ? null : sentFailure(sent);
    setSendFailure(message);

    if (message === null) {
      if ("text" in reply) { props.onSaved?.(); props.onSent?.(focus); }

      await refetch();
    }
  };

  const send = async () => {
    const focus = captureFocus();
    const body = text();

    if (body.trim() === "" || sending()) return;
    const id = props.id;
    const answering = open() !== undefined;
    setSending(true);
    // Comment and Enter are the user's Save: a recovered comment goes out only on them.
    draft.save();
    const sent = await draft.send(() => applying(() => answering ? app.rpc("todo.answer", { id, text: body }) : app.rpc("todo.comment", { id, body })));
    setSending(false);

    if (sent.kind === "skipped" || drawer.content() !== content) return;
    const message = sent.kind === "applied" ? null : sentFailure(sent);
    setSendFailure(message);

    // A rejected call keeps the typed text; the thread catches up through `todo.commented`.
    if (message === null) { props.onSaved?.(); await refetch(); props.onSent?.(focus); }
  };

  const [copyFailure, setCopyFailure] = createSignal<string | null>(null);
  const failCopy = (message: string | null) => { setCopyFailure(message === null ? null : copy.copyDraftFailure(message)); };

  // U7310e: a comment's row opens Reply and Copy in the native menu.
  let section: HTMLElement | undefined;

  const commentMenu = createRowMenu(() => section, "[data-comment]", (row, x, y) => {
    const comment = thread.find(item => String(item.id) === row.dataset.comment);

    if (comment) void contextMenu(app, [
      ...(comment.author.kind === "agent" ? [{ id: "reply", label: copy.reply, run: () => field?.focus() }] : []),
      { id: "copy", label: copy.copy, run: () => { void failureOf(() => writeText(app, comment.body)).then(failCopy); } },
    ], x, y);
  });

  const renderEntry = (entry: Entry) => renderComment(entry.comment);

  const renderComment = (comment: Comment) => comment.question ? <TodoQuestion comment={comment} question={comment.question} author={author(comment)} time={copy.commentTime(comment.created_at, now())} answered={answerOf(comment)} disabled={sending()} choose={choice => void answer({ choice })} /> : renderPlain(comment);

  const renderPlain = (comment: Comment) => <div class="todo-comment" data-comment={comment.id}>
      <p class="todo-comment-head"><Show when={glyphOf(comment)} fallback={<Show when={comment.author.kind === "agent"}><span class="todo-comment-glyph-gap" aria-hidden="true" /></Show>}>{(node) => <KindGlyph kind={shownKind(node().status, rail.dismissed(node()))} />}</Show><span class="todo-comment-author">{author(comment)}</span> <time datetime={new Date(comment.created_at).toISOString()}>{copy.commentTime(comment.created_at, now())}</time>
        <span class="todo-comment-actions"><CopyButton data-button="icon" class="word" app={app} text={comment.body} aria-label={copy.copy} onSuccess={() => failCopy(null)} onFailure={error => failCopy(plainFailure(error))}><Icon name="copy" /></CopyButton>
          <Show when={comment.author.kind === "agent"}><IconButton aria-label={copy.reply} onClick={() => field?.focus()}><Icon name="reply" /></IconButton></Show></span></p>
      <Show when={glyphOf(comment)}>{(node) => <Show when={!rail.dismissed(node())}><FailureLine status={node().status} dismiss={() => rail.dismiss(node())} /></Show>}</Show>
      {/* U7312a: an Agent's comment is Markdown with a closed fold; the user's stays as typed. */}
      <Show when={comment.author.kind === "agent"} fallback={<p class="todo-comment-body">{comment.body}</p>}><Markdown class="todo-comment-body" body={comment.body} /></Show>
    </div>;

  // U7310d: the thread's failures show as toasts.
  createMessageToast({ started: true, get message() { return failure(); }, dismiss: () => dismiss(loaded()), recover: { run: () => refetch(), label: copy.commentRetry } });
  createMessageToast({ started: true, get message() { return sendFailure(); }, dismiss: () => setSendFailure(null) });
  createMessageToast({ started: true, get message() { return copyFailure(); }, dismiss: () => setCopyFailure(null) });

  const holdComments = holdingPlace(scrollingParent);

  return <section class="todo-comments" aria-label={copy.activity} ref={element => { section = element; holdComments(element); }} onContextMenu={commentMenu}>
    <div class="todo-activity-head"><h3>{copy.activity}</h3>{history.copy}</div>
    <Show when={(history.changes()?.length ?? 0) > 0}>
      <Collapsible.Root open={historyExpanded()} onOpenChange={open => setHistoryExpanded(open)}>
        <Collapsible.Trigger data-button="quiet" class="word todo-history-line"><Icon name={historyExpanded() ? "down" : "right"} />{copy.historyEntries(history.changes()!.length)}</Collapsible.Trigger>
        <Collapsible.Content class="todo-activity-entries"><For each={history.changes()}>{history.entry}</For></Collapsible.Content>
      </Collapsible.Root>
    </Show>
    <Collapsible.Root open={expanded()} onOpenChange={open => setExpanded(open)}>
      <Show when={older().length > 0}><Collapsible.Trigger data-button="quiet" class="word todo-older">{copy.olderActivity(older().length)}</Collapsible.Trigger></Show>
      <Collapsible.Content class="todo-activity-entries"><For each={older()}>{renderEntry}</For></Collapsible.Content>
    </Collapsible.Root>
    <div class="todo-activity-entries"><For each={recent()}>{renderEntry}</For></div>
    {/* A live region announces only a change to a region already in the page (U3776), so it stays mounted and empty until a comment arrives; it is hidden and holds no place. */}
    <p class="todo-comments-live" role="status" aria-live="polite" aria-atomic="true">{announcement()}</p>
    <div class="todo-composer"><Mentions.Root inputValue={text()} onDismiss={slash.close} items={slash.items()} highlightedValue={slash.highlighted()} onHighlightChange={slash.setHighlighted} onSelect={slash.complete}>
      <Mentions.Field class="todo-comment-field" rows={2} aria-label={copy.commentField} placeholder={open() ? copy.answerPlaceholder(author(open()!)) : copy.commentPlaceholder} value={text()} open={slash.items().length > 0} ref={(element: HTMLTextAreaElement) => { field = element; }}
        onInput={(event) => { const typed = event.currentTarget; slash.typed(typed); draft.keep({ text: typed.value }, { start: typed.selectionStart, end: typed.selectionEnd, direction: typed.selectionDirection }); }} onSelect={(event) => slash.caret(event.currentTarget.selectionStart)}
        onKey={(event) => {
          if (slash.escaped(event)) return;

          if (event.key === "Escape" && triage.on()) { event.preventDefault(); drawer.close("key"); rowButtonOf(props.id)?.focus(); }

          if (event.key === "Enter" && !event.shiftKey && !event.isComposing) { event.preventDefault(); void send(); }
        }} />
      <Mentions.List label={copy.commentCommands} items={slash.items()} wide side="top" row={item => isSlashRow(item) ? <SlashRowView row={item} word={slash.word()} /> : item.label} />
    </Mentions.Root></div>
    <p class="todo-comments-send"><BusyButton kind="icon" class="word" busy={sending()} disabled={text().trim() === ""} busyLabel={copy.sending} aria-label={copy.comment} onClick={() => send()}><Icon name="send" /></BusyButton></p>
  </section>;
};
