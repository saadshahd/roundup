---------------------------- MODULE TypedDelivery ----------------------------
\* covers: crates/messages/src/note_inbox.rs (load_typed_queue, deliver_typed),
\*         crates/messages/src/delivery.rs (apply_status, on_idle),
\*         crates/agents/src/steer.rs (Shared::prompt write effect),
\*         crates/agents/src/agent/fold.rs (Facts.user_submit),
\*         crates/terminal/src/input.rs (write_when_clear), crates/terminal/src/draft.rs (Line)
\* synced: ef167a7d06 plus the guard (scenarios/typed-delivery-guard.md TG2-TG6, TG10; rule n is TGn)
\* check: bunx everystate crates/messages/spec/TypedDelivery.tla
\* One typed message to one non-Claude Agent. PERSIST says whether the draft
\* state survives a rupd restart (choice A) or comes back "unknown" (D2 as written).
EXTENDS Naturals, Sequences

CONSTANTS PERSIST, MaxKeys, MaxRestarts, MaxCrashes

VARIABLES
    kind,      \* the Agent's Kind: "idle" | "working" | "blocked"
    draft,     \* rupd's draft state: "clear" | "open" | "unknown"
    quiet,     \* 3 s passed since the last counted user byte
    lastEnter, \* the user's latest counted byte was Enter
    box,       \* the engine's input box: "empty" | "user" | "ours" | "ours2" | "glued"
    queue,     \* the Terminal input queue: "char" | "clear" | "enter" | "effect"
    msg,       \* "queued" | "typing" | "handed" | "delivered"
    resent,    \* D10 requeued the message once
    lands,     \* times the engine received the message text
    up,        \* rupd is running
    receipt,   \* rupd's in-memory record that it awaits this message's receipt
    typedBlocked,
    keys, restarts, crashes

vars == <<kind, draft, quiet, lastEnter, box, queue, msg, resent, lands, up, receipt,
          typedBlocked, keys, restarts, crashes>>

Init ==
    /\ kind = "idle" /\ draft = "clear" /\ quiet = TRUE /\ lastEnter = FALSE
    /\ box = "empty" /\ queue = <<>> /\ msg = "queued" /\ resent = FALSE /\ lands = 0
    /\ up = TRUE /\ receipt = FALSE /\ typedBlocked = FALSE
    /\ keys = 0 /\ restarts = 0 /\ crashes = 0

\* D2: the typing gate.
Gate == kind = "idle" /\ draft = "clear" /\ quiet

\* D3: a counted user byte opens the draft before it is queued.
\* crates/agents/src/reach.rs write_terminal (user path)
UserSends(k) ==
    /\ up /\ keys < MaxKeys /\ Len(queue) < 3
    /\ draft' = "open" /\ quiet' = FALSE /\ lastEnter' = (k = "enter")
    /\ queue' = Append(queue, k) /\ keys' = keys + 1
    /\ UNCHANGED <<kind, box, msg, resent, lands, up, receipt, typedBlocked, restarts, crashes>>
UserTypes == UserSends("char")
UserClears == UserSends("clear")
UserEnters == UserSends("enter")

QuietPasses ==
    /\ ~quiet /\ quiet' = TRUE
    /\ UNCHANGED <<kind, draft, lastEnter, box, queue, msg, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>

\* D4: the engine's prompt hook confirms a submit. It clears the draft only when the
\* user's latest counted byte was Enter (a key after it may sit in the box).
Confirmed == IF ~up THEN draft
             ELSE IF draft = "clear" \/ lastEnter THEN "clear" ELSE draft

\* A queued user key reaches the engine. PTY bytes keep their order.
KeyLands ==
    /\ up /\ queue /= <<>> /\ Head(queue) \in {"char", "clear", "enter"}
    /\ box \notin {"ours", "ours2"}
    /\ queue' = Tail(queue)
    /\ \/ /\ Head(queue) = "char"
          /\ box' = (IF box \in {"empty", "user"} THEN "user" ELSE "glued")
          /\ UNCHANGED <<kind, draft, lands, msg, receipt>>
       \/ /\ Head(queue) = "clear" /\ box' = "empty"
          /\ UNCHANGED <<kind, draft, lands, msg, receipt>>
       \/ /\ Head(queue) = "enter" /\ (box = "empty" \/ kind /= "idle")
          /\ UNCHANGED <<kind, draft, box, lands, msg, receipt>>
       \/ /\ Head(queue) = "enter" /\ box /= "empty" /\ kind = "idle"
          /\ kind' = "working" /\ box' = "empty"
          /\ lands' = lands + (IF box \in {"ours", "glued"} THEN 1 ELSE IF box = "ours2" THEN 2 ELSE 0)
          /\ draft' = Confirmed
          /\ msg' = IF receipt /\ msg = "handed" /\ box /= "user" THEN "delivered" ELSE msg
          /\ receipt' = IF box /= "user" THEN FALSE ELSE receipt
    /\ UNCHANGED <<quiet, lastEnter, resent, up, typedBlocked, keys, restarts, crashes>>

\* The engine submits our own text, written with its Enter in one effect. Its prompt hook
\* carries rupd's typed header, so rupd tells it from the user's own submit.
EngineTakesOurs ==
    /\ box \in {"ours", "ours2"} /\ kind = "idle"
    /\ kind' = "working" /\ box' = "empty"
    /\ lands' = lands + (IF box = "ours2" THEN 2 ELSE 1)
    /\ draft' = draft   \* D4: a prompt rupd typed confirms nothing about the user's draft
    /\ msg' = IF up /\ receipt /\ msg = "handed" THEN "delivered" ELSE msg
    /\ receipt' = IF up THEN FALSE ELSE receipt
    /\ UNCHANGED <<quiet, lastEnter, queue, resent, up, typedBlocked, keys, restarts, crashes>>

\* deliver_typed checks the gate, then queues one write effect later (two steps: other
\* bytes can be queued between them). crates/messages/src/note_inbox.rs deliver_typed
Admit ==
    /\ up /\ msg = "queued" /\ Gate
    /\ msg' = "checked"
    /\ UNCHANGED <<queue, kind, draft, quiet, lastEnter, box, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>
Enqueue ==
    /\ up /\ msg = "checked" /\ Len(queue) < 3
    /\ msg' = "typing" /\ queue' = Append(queue, "effect")
    /\ UNCHANGED <<kind, draft, quiet, lastEnter, box, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>

\* D6: the effect runs in queue order and checks the gate inside it; paste and Enter
\* are one write, so the engine reads them before any later key.
\* crates/agents/src/steer.rs write_with effect; crates/agents/src/claude_code/submit.rs
EffectWrites ==
    /\ up /\ queue /= <<>> /\ Head(queue) = "effect" /\ msg = "typing" /\ Gate
    /\ queue' = Tail(queue)
    /\ typedBlocked' = (typedBlocked \/ kind = "blocked")
    /\ msg' = "handed" /\ receipt' = TRUE
    /\ box' = IF box = "empty" THEN "ours" ELSE IF box \in {"ours", "ours2"} THEN "ours2" ELSE "glued"
    /\ UNCHANGED <<kind, draft, quiet, lastEnter, resent, lands, up, keys, restarts, crashes>>

\* D2: the gate fails inside the effect; nothing is written.
EffectHolds ==
    /\ up /\ queue /= <<>> /\ Head(queue) = "effect" /\ ~Gate
    /\ queue' = Tail(queue)
    /\ msg' = IF msg = "typing" THEN "queued" ELSE msg
    /\ UNCHANGED <<kind, draft, quiet, lastEnter, box, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>

TurnEnds ==
    /\ kind = "working" /\ kind' = "idle"
    /\ UNCHANGED <<draft, quiet, lastEnter, box, queue, msg, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>
PromptShows ==
    /\ kind = "working" /\ kind' = "blocked"
    /\ UNCHANGED <<draft, quiet, lastEnter, box, queue, msg, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>
PromptAnswered ==
    /\ kind = "blocked" /\ kind' = "working"
    /\ UNCHANGED <<draft, quiet, lastEnter, box, queue, msg, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>

\* rupd stops: its input queue and in-memory receipt record are gone. A message whose
\* write was queued is in flight with no receipt record.
RupdStops ==
    /\ up /\ restarts < MaxRestarts
    /\ up' = FALSE /\ queue' = <<>> /\ receipt' = FALSE /\ restarts' = restarts + 1
    /\ msg' = IF msg = "typing" THEN "handed" ELSE IF msg = "checked" THEN "queued" ELSE msg
    /\ UNCHANGED <<kind, draft, quiet, lastEnter, box, resent, lands, typedBlocked, keys, crashes>>

\* rupd starts: the draft comes back saved (A) or unknown (D2 as written).
RupdStarts ==
    /\ ~up /\ up' = TRUE
    /\ draft' = IF PERSIST THEN draft ELSE "unknown"
    /\ UNCHANGED <<kind, quiet, lastEnter, box, queue, msg, resent, lands, receipt, typedBlocked, keys, restarts, crashes>>

\* D10: a handed message with no receipt record goes back to the queue once, marked resent.
\* crates/messages/src/note_inbox.rs load_typed_queue
Requeue ==
    /\ up /\ msg = "handed" /\ ~receipt /\ ~resent
    /\ msg' = "queued" /\ resent' = TRUE
    /\ UNCHANGED <<kind, draft, quiet, lastEnter, box, queue, lands, up, receipt, typedBlocked, keys, restarts, crashes>>

\* The engine crashes; a new Attempt starts with an empty box.
AttemptEnds ==
    /\ crashes < MaxCrashes
    /\ kind' = "idle" /\ box' = "empty" /\ crashes' = crashes + 1 /\ receipt' = FALSE
    \* a new Attempt's box is empty: the draft clears unless a user key is still on its way
    /\ draft' = IF \E i \in 1..Len(queue) : queue[i] /= "effect" THEN "open" ELSE "clear"
    /\ UNCHANGED <<quiet, lastEnter, queue, msg, resent, lands, up, typedBlocked, keys, restarts>>

\* 'Send now — I cleared it': runs in input-queue order, after every key sent before it.
SendNow ==
    /\ up /\ draft /= "clear" /\ msg = "queued" /\ box = "empty"
    /\ \A i \in 1..Len(queue) : queue[i] = "effect"
    /\ draft' = "clear" /\ quiet' = TRUE
    /\ UNCHANGED <<kind, lastEnter, box, queue, msg, resent, lands, up, receipt, typedBlocked, keys, restarts, crashes>>

Settled ==
    /\ \/ msg = "delivered" /\ queue = <<>> /\ kind = "idle" /\ up
       \/ msg = "handed" /\ resent /\ ~receipt /\ up
       \* the model's key budget is spent with text left in the box: it waits on your draft
       \/ msg = "queued" /\ box = "user" /\ keys = MaxKeys
    /\ UNCHANGED vars

Next ==
    \/ UserTypes \/ UserClears \/ UserEnters \/ QuietPasses \/ KeyLands
    \/ Admit \/ Enqueue \/ EffectWrites \/ EffectHolds \/ EngineTakesOurs
    \/ TurnEnds \/ PromptShows \/ PromptAnswered
    \/ RupdStops \/ RupdStarts \/ Requeue \/ AttemptEnds \/ SendNow \/ Settled

Fairness ==
    /\ WF_vars(QuietPasses) /\ WF_vars(KeyLands) /\ WF_vars(Admit) /\ WF_vars(Enqueue)
    /\ WF_vars(EffectWrites) /\ WF_vars(EffectHolds) /\ WF_vars(EngineTakesOurs)
    /\ SF_vars(TurnEnds) /\ WF_vars(PromptAnswered) /\ WF_vars(RupdStarts)
    /\ WF_vars(Requeue) /\ SF_vars(SendNow)

Spec == Init /\ [][Next]_vars /\ Fairness

\* No message is typed onto the user's draft.
NeverGlued == box /= "glued"
\* D5: nothing is written while the Agent is Blocked.
NeverTypedWhileBlocked == ~typedBlocked
\* The text lands at most once, or twice when it was marked resent.
AtMostOnceUnlessResent == lands <= (IF resent THEN 2 ELSE 1)
DeliveredLanded == msg = "delivered" => lands >= 1
\* Every message is delivered in the end, or shows "typed once, never confirmed" after its
\* one resend. A held message is released by the user's submit or by Send now.
\* A user who leaves text in the box for good keeps the message "waiting on your draft".
EventuallyDelivered ==
    \/ <>(msg = "delivered" \/ (msg = "handed" /\ resent /\ ~receipt))
    \/ <>[](box = "user" /\ msg \in {"queued", "typing"})
=============================================================================
