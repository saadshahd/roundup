---- MODULE BoardNotes ----
\* covers: apps/desktop/drafts/board-annotate/index.html (App: shown, openEditor, save, remove, sendNotes, closeBoard, onLipUp, onKey)
\* synced: a1319a4e96 plus the 2026-12-18 working tree
EXTENDS Naturals, FiniteSets

CONSTANTS MaxNotes, MaxSends

VARIABLES open, editor, dirty, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent

vars == <<open, editor, dirty, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>
Ids == 1..MaxNotes

Init ==
  /\ open = TRUE /\ editor = "closed" /\ dirty = FALSE
  /\ notes = {} /\ made = 0 /\ inflight = {} /\ sendingIds = {}
  /\ sent = [n \in Ids |-> 0] /\ removed = {} /\ gone = {} /\ status = "idle" /\ sends = 0 /\ lostText = FALSE /\ goneSent = FALSE

\* index.html onKey: N with a selection opens an empty editor
OpenNew == open /\ editor = "closed" /\ made < MaxNotes
  /\ editor' = "new" /\ dirty' = FALSE
  /\ UNCHANGED <<open, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* index.html note-pin onClick: openEditor(p.note.ids, p.note), prefilled
OpenEdit == open /\ editor = "closed" /\ (notes \ sendingIds \ gone) # {}
  /\ editor' = "edit" /\ dirty' = TRUE
  /\ UNCHANGED <<open, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* textarea onChange; the Board is inert while shut, so no typing then
Type == open /\ editor # "closed" /\ ~dirty /\ dirty' = TRUE
  /\ UNCHANGED <<open, editor, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* index.html save(): Enter keeps the note
Save == open /\ editor # "closed" /\ dirty
  /\ (IF editor = "new" THEN notes' = notes \cup {made + 1} /\ made' = made + 1 ELSE UNCHANGED <<notes, made>>)
  /\ editor' = "closed" /\ dirty' = FALSE
  /\ UNCHANGED <<open, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* textarea onKeyDown Escape: the user drops what they typed on purpose
Cancel == open /\ editor # "closed" /\ editor' = "closed" /\ dirty' = FALSE
  /\ UNCHANGED <<open, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* index.html onLipUp -> closeBoard(): the bottom handle is the only close; the editor and its text stay
CloseByHandle == open /\ open' = FALSE
  /\ UNCHANGED <<editor, dirty, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* index.html onKey: ⌘S, the App's Board shortcut
OpenBoard == ~open /\ open' = TRUE
  /\ UNCHANGED <<editor, dirty, notes, made, inflight, sendingIds, sent, removed, gone, status, sends, lostText, goneSent>>

\* index.html remove(): trash in the list or the editor
Remove == open /\ \E n \in notes \ sendingIds \ gone :
  /\ notes' = notes \ {n} /\ removed' = removed \cup {n}
  /\ UNCHANGED <<open, editor, dirty, made, inflight, sendingIds, sent, gone, status, sends, lostText, goneSent>>

\* Excalidraw Delete with the editor shut (an open editor holds the keys); index.html shown hides the note
DeleteShape == open /\ editor = "closed" /\ \E n \in notes \ gone :
  /\ gone' = gone \cup {n}
  /\ UNCHANGED <<notes, open, editor, dirty, made, inflight, sendingIds, sent, removed, status, sends, lostText, goneSent>>

\* Excalidraw Undo: the shape comes back, and shown shows its note again
UndoDelete == open /\ editor = "closed" /\ \E n \in gone :
  /\ gone' = gone \ {n}
  /\ UNCHANGED <<open, editor, dirty, notes, made, inflight, sendingIds, sent, removed, status, sends, lostText, goneSent>>

\* index.html sendNotes(): batch = notes not in flight; flying gains the batch; the editor stays
Send == open /\ sends < MaxSends /\ (notes \ sendingIds \ gone) # {}
  /\ LET batch == notes \ sendingIds \ gone IN
     /\ inflight' = inflight \cup {[k |-> sends + 1, ids |-> batch]}
     /\ sendingIds' = sendingIds \cup batch
     /\ goneSent' = (goneSent \/ (batch \cap gone) # {})
  /\ status' = "sending" /\ sends' = sends + 1
  /\ UNCHANGED <<open, editor, dirty, notes, made, sent, removed, gone, lostText>>

\* index.html sendNotes() timeout, delivered: drop the batch, setSend({kind: "sent"})
Deliver == \E b \in inflight :
  /\ notes' = notes \ b.ids /\ sent' = [n \in Ids |-> sent[n] + (IF n \in b.ids THEN 1 ELSE 0)]
  /\ inflight' = inflight \ {b} /\ sendingIds' = sendingIds \ b.ids /\ status' = "sent"
  /\ UNCHANGED <<open, editor, dirty, made, removed, gone, sends, lostText, goneSent>>

\* index.html sendNotes() timeout, fails or no reply; the drop-with-shape effect then drops notes whose shape went
Fail == \E b \in inflight : \E s \in {"failed", "unknown"} :
  /\ inflight' = inflight \ {b} /\ sendingIds' = sendingIds \ b.ids /\ status' = s
  /\ UNCHANGED <<open, editor, dirty, notes, made, sent, removed, gone, sends, lostText, goneSent>>

Next == OpenNew \/ OpenEdit \/ Type \/ Save \/ Cancel \/ CloseByHandle \/ OpenBoard \/ Remove \/ DeleteShape \/ UndoDelete \/ Send \/ Deliver \/ Fail

\* A note leaves only when you remove it or the Agent gets it; deleting its shape only hides it, so Undo brings it back.
NoteKept == \A n \in 1..made : n \in notes \/ n \in removed \/ sent[n] >= 1
\* The Agent never gets the same note twice.
SentOnce == \A n \in Ids : sent[n] <= 1
\* Closing the Board never throws away a note you are typing.
TypingKept == ~lostText
\* A note whose shape is deleted never goes out in a send.
GoesWithShape == ~goneSent

Spec == Init /\ [][Next]_vars
====
