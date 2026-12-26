"""Reads what agent programs keep of a session into one list of events with real times.

A session is {id, agent, typed, timed, events}; its events, oldest first:
  prompt    what the person typed
  wake      the program woke the model itself (a background task ended)
  reply     one model message: text, tools, `from` when it began and `ends` when it closed the turn
  tool_end  a tool returned: ok, error, denied or stopped
  stop      the person interrupted
  error     the model service failed
"""

import json
import re
import sqlite3
from datetime import datetime
from pathlib import Path

INJECTED = re.compile(
    r"^\s*(<(local-command|bash-|task-notification|system-reminder|system_instruction|teammate-message|"
    r"environment_context|user_instructions|permissions|turn_aborted|skill|user_shell_command|subagent_notification|"
    r"codex_internal_context|recommended_plugins|hook_prompt|goal_context)|Caveat: |# AGENTS\.md instructions|"
    r"This session is being continued|Base directory for this skill|Another language model started|"
    r"Stop hook feedback|\[Request interrupted)")
PROPOSED = re.compile(r"<proposed_plan>(.*?)</proposed_plan>", re.S)
WRAPPED = re.compile(r"<(system-reminder|ide_opened_file|ide_selection|ide_diagnostics)>.*?</\1>\s*", re.S)
COMMAND = re.compile(r"<command-name>\s*(/?[^<\s]+)\s*</command-name>")
ARGS = re.compile(r"<command-args>(.*?)</command-args>", re.S)
DENIED = re.compile(
    r"The user doesn't want to (proceed|take this action)|User (rejected|declined)|rejected by user|"
    r"user rejected permission|user dismissed this question|rejected by the user", re.I)
SAID = re.compile(r"the user said:\s*(.+)", re.S)
UNASKED = {"bypassPermissions", "auto", "dontAsk"}
QUESTION = {"AskUserQuestion", "request_user_input", "question"}
PLAN = {"ExitPlanMode", "plan_exit"}
SUBAGENT = {"Task", "Agent", "task", "spawn_agent"}
EDIT = {"Edit", "Write", "MultiEdit", "NotebookEdit", "apply_patch", "edit", "write", "patch"}


def seconds(stamp):
    if isinstance(stamp, (int, float)):
        return stamp / 1000 if stamp > 1e11 else float(stamp)
    try:
        return datetime.fromisoformat(str(stamp).replace("Z", "+00:00")).timestamp()
    except ValueError:
        return None


def json_lines(path):
    with path.open(errors="replace") as lines:
        for line in lines:
            try:
                row = json.loads(line)
            except ValueError:
                continue
            if isinstance(row, dict):
                yield row


def words(content):
    if isinstance(content, str):
        return content
    parts = [p for p in content or [] if isinstance(p, dict)]
    return "\n".join(p.get("text") or "" for p in parts if p.get("type") in ("text", "input_text", "output_text"))


def typed_words(content):
    """What the person typed, without what the program put around it; empty when nobody typed it."""
    text = words(content)
    if command := COMMAND.search(text):
        args = ARGS.search(text)
        return f"{command[1]} {args[1] if args else ''}".strip()
    text = WRAPPED.sub("", text).split("## My request for Codex:")[-1].strip()
    return "" if INJECTED.match(text) else text


def tool_kind(name):
    for kind, names in (("question", QUESTION), ("plan", PLAN), ("subagent", SUBAGENT), ("edit", EDIT)):
        if name in names:
            return kind
    return "shell"


def tool(call, name, given, t):
    given = given if isinstance(given, dict) else {}
    made = {"id": call, "tool": tool_kind(name), "t": t}
    if made["tool"] in ("question", "plan"):
        made["dialog"] = made["tool"]
    asked = (given.get("questions") or [{}])[0] if made["tool"] == "question" else {}
    if isinstance(asked, dict) and asked:
        options = [o.get("label", "") if isinstance(o, dict) else str(o) for o in asked.get("options") or []]
        made |= {"question": asked.get("question", ""), "options": options}
    if made["tool"] == "plan" and given.get("plan"):
        made["text"] = given["plan"]
    if given.get("run_in_background"):
        made["background"] = True
    return made


def claude_code(path):
    events, replies, tools, mode, meta = [], {}, {}, None, {}
    for row in json_lines(path):
        kind, t = row.get("type"), seconds(row.get("timestamp"))
        mode = row.get("permissionMode") or mode
        if kind not in ("user", "assistant") or t is None or row.get("isSidechain"):
            continue
        meta.setdefault("id", row.get("sessionId"))
        meta.setdefault("entry", row.get("entrypoint", "cli"))
        meta.setdefault("harness", row.get("harness", "claude"))
        message = row.get("message") or {}
        content = message.get("content")
        if kind == "assistant":
            if row.get("isApiErrorMessage") or message.get("model") == "<synthetic>":
                events.append({"t": t, "ev": "error", "text": words(content)})
                continue
            key = message.get("id") or row.get("uuid")
            reply = replies.get(key)
            if not reply:
                reply = replies[key] = {"t": t, "from": t, "ev": "reply", "text": "", "tools": []}
                events.append(reply)
            reply["t"] = t
            reply["ends"] = message.get("stop_reason") == "end_turn"
            reply["text"] = "\n\n".join(x for x in (reply["text"], words(content)) if x)
            for part in content if isinstance(content, list) else []:
                if part.get("type") == "tool_use" and part["id"] not in tools:
                    made = tool(part["id"], part.get("name"), part.get("input"), t)
                    tools[part["id"]] = made
                    reply["tools"].append(made)
            continue
        results = [p for p in content if isinstance(p, dict) and p.get("type") == "tool_result"] if isinstance(content, list) else []
        for result in results:
            text = words(result.get("content"))
            extra = row.get("toolUseResult")
            made = tools.get(result.get("tool_use_id"), {})
            denied = DENIED.search(text[:400])
            if denied and made and not made.get("dialog"):
                if mode in UNASKED:
                    denied = None
                else:
                    made["dialog"] = "permission"
            outcome = ("denied" if denied else "stopped" if isinstance(extra, dict) and extra.get("interrupted")
                       else "error" if result.get("is_error") else "ok")
            if denied and (said := SAID.search(text)):
                events.append({"t": t, "ev": "tool_end", "id": result["tool_use_id"], "outcome": "denied"})
                events.append({"t": t, "ev": "prompt", "text": said[1].strip()})
                continue
            events.append({"t": t, "ev": "tool_end", "id": result.get("tool_use_id"), "outcome": outcome})
        text = words(content)
        if text.startswith("[Request interrupted by user"):
            if not (events and events[-1].get("outcome") == "denied"):
                events.append({"t": t, "ev": "stop"})
        elif "<task-notification>" in text[:200] or (row.get("origin") or {}).get("kind", "human") != "human":
            events.append({"t": t, "ev": "wake"})
        elif not row.get("isMeta") and not row.get("isCompactSummary") and not results and (said := typed_words(content)):
            events.append({"t": t, "ev": "prompt", "text": said, "command": bool(COMMAND.search(text))})
    typed = not str(meta.get("entry")).startswith("sdk") and meta.get("harness") == "claude"
    return [{"id": meta.get("id") or path.stem, "agent": "claude_code", "typed": typed, "timed": True, "events": events}]


def wall_time(payload, text):
    took = payload.get("duration")
    if isinstance(took, dict):
        return took.get("secs", 0) + took.get("nanos", 0) / 1e9
    said = re.search(r"Wall time: ([\d.]+) seconds", text)
    return float(said[1]) if said else None


def with_plans(events):
    """Codex ends a turn with a plan and asks about it; its "yes" is kept as one fixed prompt."""
    made, waiting = [], None
    for event in events:
        if event["ev"] == "prompt" and waiting:
            agreed = event["text"].startswith("Implement the plan")
            made.append({"t": event["t"], "ev": "tool_end", "id": waiting, "outcome": "ok" if agreed else "denied"})
            waiting = None
            if agreed:
                continue
        plan = PROPOSED.search(event["text"]) if event["ev"] == "reply" and not event["tools"] else None
        if plan:
            waiting = f"plan-{event['t']}"
            asked = {"id": waiting, "tool": "plan", "t": event["t"], "dialog": "plan", "text": plan[1].strip()}
            event = event | {"text": event["text"].replace(plan[0], "").strip(), "tools": [asked], "ends": False}
        made.append(event)
    return made


def codex(path):
    rows = list(json_lines(path))
    meta = next((r.get("payload") or {} for r in rows if r.get("type") == "session_meta"), {})
    by_event = any((r.get("payload") or {}).get("type") == "user_message" for r in rows if r.get("type") == "event_msg")
    events, tools, reply, returned, asks, reviewer = [], {}, None, True, False, "user"

    def current(t, fresh):
        nonlocal reply, returned
        if fresh or returned or reply is None:
            reply, returned = {"t": t, "from": t, "ev": "reply", "text": "", "tools": [], "ends": False}, False
            events.append(reply)
        reply["t"] = t
        return reply

    for row in rows:
        payload, t = row.get("payload"), seconds(row.get("timestamp"))
        if not isinstance(payload, dict) or t is None:
            continue
        kind = payload.get("type")
        if row["type"] == "turn_context":
            asks = payload.get("approval_policy") not in ("never", None)
            reviewer = payload.get("approvals_reviewer") or "user"
        elif kind == "user_message" or (kind == "message" and payload.get("role") == "user" and not by_event):
            if said := typed_words(payload.get("message") or payload.get("content")):
                events.append({"t": t, "ev": "prompt", "text": said})
                returned = True
        elif kind == "message" and payload.get("role") == "assistant":
            made = current(t, bool(reply and (reply["tools"] or reply["text"])))
            made["text"] = words(payload.get("content"))
        elif kind in ("function_call", "custom_tool_call", "local_shell_call"):
            try:
                given = json.loads(payload.get("arguments") or "{}")
            except ValueError:
                given = {}
            made = tool(payload.get("call_id"), payload.get("name", "shell"), given, t)
            escalated = isinstance(given, dict) and (
                given.get("sandbox_permissions") == "require_escalated" or given.get("with_escalated_permissions"))
            made["escalated"] = bool(escalated and asks and reviewer == "user")
            tools[made["id"]] = made
            current(t, False)["tools"].append(made)
        elif kind == "exec_command_end" and payload.get("call_id") in tools:
            tools[payload["call_id"]]["took"] = wall_time(payload, "")
        elif kind in ("function_call_output", "custom_tool_call_output"):
            made = tools.get(payload.get("call_id"), {})
            output = payload.get("output")
            text = output if isinstance(output, str) else json.dumps(output)
            denied = DENIED.search(text[:300])
            took = made.get("took") or wall_time({}, text[:300])
            # The program keeps no line for an approval; the time beyond the command's own is the wait.
            waited = t - made.get("t", t) - (took or 0) if took is not None else 0
            if made and (denied or (made.pop("escalated", False) and waited >= 1)):
                made.setdefault("dialog", "permission")
                made["waited"] = waited
            events.append({"t": t, "ev": "tool_end", "id": payload.get("call_id"), "outcome": "denied" if denied else "ok"})
            returned = True
        elif kind == "turn_aborted":
            events.append({"t": t, "ev": "stop"})
            returned = True
        elif kind == "error":
            events.append({"t": t, "ev": "error", "text": payload.get("message", "")})
        elif kind in ("task_complete", "turn_complete") and reply and not reply["tools"]:
            reply["ends"] = True
    source = meta.get("source")
    child = isinstance(source, dict) or meta.get("thread_source") == "subagent"
    typed = not child and source != "exec" and "exec" not in str(meta.get("originator"))
    return [{"id": meta.get("id") or path.stem, "agent": "codex", "typed": typed, "timed": True,
             "events": with_plans(events)}]


def opencode(info, messages):
    events = []
    for message in sorted(messages, key=lambda m: m["info"].get("time", {}).get("created", 0)):
        head, parts = message["info"], message["parts"]
        clock = head.get("time") or {}
        began = seconds(clock.get("created", 0))
        if head.get("summary") is True or head.get("mode") == "compaction":
            continue
        if head.get("role") == "user":
            text = "\n".join(p.get("text", "") for p in parts if p.get("type") == "text" and not p.get("synthetic"))
            if said := typed_words(text):
                events.append({"t": began, "ev": "prompt", "text": said})
            continue
        calls, ends, last = [], [], began
        for part in parts:
            state = part.get("state") if isinstance(part.get("state"), dict) else {}
            span = state.get("time") or part.get("time") or {}
            if part.get("type") != "tool":
                last = max(last, seconds(span.get("end") or 0))
                continue
            start = seconds(span.get("start") or clock.get("completed") or clock.get("created", 0))
            made = tool(part.get("callID") or part.get("id"), part.get("tool"), state.get("input"), start)
            made["id"] = part.get("id", made["id"]) if made["id"] == "REDACTED" else made["id"]
            denied = DENIED.search(str(state.get("error", ""))[:300])
            if denied:
                made.setdefault("dialog", "permission")
            stopped = "abort" in str(state.get("error", "")).lower()
            outcome = "denied" if denied else "stopped" if stopped else "error" if state.get("status") == "error" else "ok"
            calls.append(made)
            ends.append({"t": seconds(span.get("end") or 0) or start, "ev": "tool_end", "id": made["id"], "outcome": outcome})
        said = "\n\n".join(p["text"] for p in parts if p.get("type") == "text" and p.get("text"))
        at = min([c["t"] for c in calls] or [max(last, seconds(clock.get("completed") or 0))])
        if said or calls:
            events.append({"t": at, "from": began, "ev": "reply", "text": said, "tools": calls,
                           "ends": head.get("finish") == "stop"})
        events += sorted(ends, key=lambda e: e["t"])
        error = (head.get("error") or {}).get("name")
        if error:
            over = max([at] + [e["t"] for e in ends] + [seconds(clock.get("completed") or 0)])
            events.append({"t": over, "ev": "stop" if error == "MessageAbortedError" else "error", "text": error})
    return {"id": info.get("id"), "agent": "opencode", "typed": not info.get("parentID"), "timed": True, "events": events}


def opencode_export(path):
    whole = json.loads(path.read_text(errors="replace"))
    return [opencode(whole.get("info") or {}, whole["messages"])]


def opencode_storage(root):
    """The older store: one small file per session, message and part."""
    found = []
    for path in sorted((root / "session").glob("*/ses_*.json")):
        info = json.loads(path.read_text())
        messages = []
        for one in (root / "message" / info["id"]).glob("*.json"):
            head = json.loads(one.read_text())
            parts = [json.loads(p.read_text()) for p in sorted((root / "part" / head["id"]).glob("*.json"))]
            messages.append({"info": head, "parts": parts})
        found.append(opencode(info, messages))
    return found


def opencode_database(path):
    db = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
    try:
        parts, messages = {}, {}
        for key, owner, data in db.execute("select id, message_id, data from part order by id"):
            parts.setdefault(owner, []).append(json.loads(data) | {"id": key})
        for key, owner, data in db.execute("select id, session_id, data from message order by id"):
            messages.setdefault(owner, []).append({"info": json.loads(data), "parts": parts.get(key, [])})
        rows = db.execute("select id, parent_id from session").fetchall()
    finally:
        db.close()
    return [opencode({"id": key, "parentID": parent}, messages.get(key, [])) for key, parent in rows]


def shared_lines(path):
    """The merged one-line-per-session form people publish. It keeps no time for a tool, so nothing is cut from it."""
    found = []
    for row in json_lines(path):
        events, name = [], str(row.get("source") or row.get("model") or "")
        for message in row.get("messages") or []:
            t = seconds(message.get("timestamp"))
            if t is None:
                continue
            if message.get("role") == "user":
                text = words(message.get("content"))
                if text.startswith("[Request interrupted"):
                    events.append({"t": t, "ev": "stop"})
                elif said := typed_words(text):
                    events.append({"t": t, "ev": "prompt", "text": said, "command": bool(COMMAND.search(text))})
                continue
            tools = [tool(None, u.get("tool"), u.get("input"), t) for u in message.get("tool_uses") or []]
            text = words(message.get("content"))
            if text or tools:
                events.append({"t": t, "from": t, "ev": "reply", "text": text, "tools": tools, "ends": False})
        agent = "opencode" if "opencode" in name else "codex" if re.match(r"codex|gpt", name) else "claude_code"
        known = row.get("source") in (None, "claude", "codex", "opencode")
        found.append({"id": row.get("session_id"), "agent": agent, "typed": known, "timed": False, "events": events})
    return found


def reader(path):
    if path.name.endswith(".db"):
        return opencode_database
    with path.open(errors="replace") as text:
        head = text.read(200_000)
    if re.match(r'\s*\{\s*"info"\s*:', head):
        return opencode_export
    if '"session_meta"' in head[:20_000]:
        return codex
    if '"messages"' in head and '"session_id"' in head[:2_000]:
        return shared_lines
    if '"sessionId"' in head and re.search(r'"type"\s*:\s*"(user|assistant)"', head):
        return claude_code
    return None


def read(paths):
    """Every session under the given files and folders. A file that is no transcript is left out."""
    found = []
    for root in map(Path, paths):
        if (root / "storage/session").is_dir():
            found += opencode_storage(root / "storage")
        if (root / "session").is_dir() and (root / "message").is_dir():
            found += opencode_storage(root)
            continue
        inside = sorted(root.rglob("*")) if root.is_dir() else [root]
        for path in inside:
            wanted = path.suffix in (".jsonl", ".json") or path.name == "opencode.db"
            if not wanted or not path.is_file() or "storage" in path.relative_to(root).parts[:1]:
                continue
            try:
                if read_one := reader(path):
                    found += read_one(path)
            except (ValueError, KeyError, TypeError, AttributeError, sqlite3.Error) as err:
                print(f"left out one file: {type(err).__name__}")
    for session in found:
        session["events"].sort(key=lambda e: e["t"])
    return [s for s in found if s["events"]]
