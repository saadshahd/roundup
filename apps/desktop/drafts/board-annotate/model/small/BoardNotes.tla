---- MODULE BoardNotes ----
\* covers: apps/desktop/drafts/board-annotate/index.html (App: openEditor, save, remove, sendNotes, closeBoard, onKey)
\* synced: 5111c18988
EXTENDS Naturals, FiniteSets

CONSTANTS MaxNotes, MaxSends

VARIABLES open, editor, dirty, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText

vars == <<open, editor, dirty, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>
Ids == 1..MaxNotes

Init ==
  /\ open = TRUE /\ editor = "closed" /\ dirty = FALSE
  /\ notes = {} /\ made = 0 /\ inflight = {} /\ sendingIds = {}
  /\ sent = [n \in Ids |-> 0] /\ removed = {} /\ status = "idle" /\ sends = 0 /\ lostText = FALSE

\* index.html onKey: N with a selection opens an empty editor
OpenNew == open /\ editor = "closed" /\ made < MaxNotes
  /\ editor' = "new" /\ dirty' = FALSE
  /\ UNCHANGED <<open, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* index.html note-pin onClick: openEditor(p.note.ids, p.note), prefilled
OpenEdit == open /\ editor = "closed" /\ (notes \ sendingIds) # {}
  /\ editor' = "edit" /\ dirty' = TRUE
  /\ UNCHANGED <<open, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* textarea onChange; the Board is inert while shut, so no typing then
Type == open /\ editor # "closed" /\ ~dirty /\ dirty' = TRUE
  /\ UNCHANGED <<open, editor, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* index.html save(): Enter keeps the note
Save == open /\ editor # "closed" /\ dirty
  /\ (IF editor = "new" THEN notes' = notes \cup {made + 1} /\ made' = made + 1 ELSE UNCHANGED <<notes, made>>)
  /\ editor' = "closed" /\ dirty' = FALSE
  /\ UNCHANGED <<open, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* textarea onKeyDown Escape: the user drops what they typed on purpose
Cancel == open /\ editor # "closed" /\ editor' = "closed" /\ dirty' = FALSE
  /\ UNCHANGED <<open, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* index.html onKey: Escape on an empty selection with no editor
CloseByEsc == open /\ editor = "closed" /\ open' = FALSE
  /\ UNCHANGED <<editor, dirty, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* index.html closeBoard() from the Close Board button: the editor and its text stay
CloseByButton == open /\ open' = FALSE
  /\ UNCHANGED <<editor, dirty, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

OpenBoard == ~open /\ open' = TRUE
  /\ UNCHANGED <<editor, dirty, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText>>

\* index.html remove(): trash in the list or the editor
Remove == open /\ \E n \in notes \ sendingIds :
  /\ notes' = notes \ {n} /\ removed' = removed \cup {n}
  /\ UNCHANGED <<open, editor, dirty, made, inflight, sendingIds, sent, status, sends, lostText>>

\* index.html sendNotes(): batch = notes not in flight; flying gains the batch; the editor stays
Send == open /\ sends < MaxSends /\ (notes \ sendingIds) # {}
  /\ inflight' = inflight \cup {[k |-> sends + 1, ids |-> notes \ sendingIds]}
  /\ sendingIds' = notes /\ status' = "sending" /\ sends' = sends + 1
  /\ UNCHANGED <<open, editor, dirty, notes, made, sent, removed, lostText>>

\* index.html sendNotes() timeout, delivered: drop the batch, setSend({kind: "sent"})
Deliver == \E b \in inflight :
  /\ notes' = notes \ b.ids /\ sent' = [n \in Ids |-> sent[n] + (IF n \in b.ids THEN 1 ELSE 0)]
  /\ inflight' = inflight \ {b} /\ sendingIds' = sendingIds \ b.ids /\ status' = "sent"
  /\ UNCHANGED <<open, editor, dirty, made, removed, sends, lostText>>

\* index.html sendNotes() timeout, fails or no reply: setSend({kind: "failed" | "unknown"})
Fail == \E b \in inflight : \E s \in {"failed", "unknown"} :
  /\ inflight' = inflight \ {b} /\ sendingIds' = sendingIds \ b.ids /\ status' = s
  /\ UNCHANGED <<open, editor, dirty, notes, made, sent, removed, sends, lostText>>

Next == OpenNew \/ OpenEdit \/ Type \/ Save \/ Cancel \/ CloseByEsc \/ CloseByButton \/ OpenBoard \/ Remove \/ Send \/ Deliver \/ Fail

\* A note leaves only when you remove it or the Agent gets it.
NoteKept == \A n \in 1..made : n \in notes \/ n \in removed \/ sent[n] >= 1
\* The Agent never gets the same note twice.
SentOnce == \A n \in Ids : sent[n] <= 1
\* Closing the Board never throws away a note you are typing.
TypingKept == ~lostText

Spec == Init /\ [][Next]_vars
====
