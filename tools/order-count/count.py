#!/usr/bin/env python3
"""Counts the orders a model took more than once, and the ones it never took, on this Mac.

It compares two records that are already on disk: what the roundup Daemon accepted (each Project's
database) and what Claude Code gave its model (the transcripts). It opens both read-only, uses no
network, and prints counts and dates only. `--explain` also prints where each one is, for your eyes.
"""

import argparse
import collections
import datetime
import glob
import hashlib
import json
import os
import re
import sqlite3
import sys
import time
import urllib.parse

VERSION = 1
OLDEST_SCHEMA = 121
NEWEST_SCHEMA = 132
COLUMNS = {
    "messages": "id from_actor to_id kind body reply_to status reason at payload",
    "message_urgent": "message_id",
    "message_inbox_last": "receiver session",
    "message_restarts": "agent note",
    "instruction_revisions": "revision agent work message",
    "instruction_deliveries": "id revision attempt text state first message started",
    "nodes": "id conversation_id engine machine",
    "closed_sources": "source agent",
    "wakes": "due_at",
}

HOUR = 3_600_000
SETTLE = HOUR
CLOCK_SLACK = 60_000
LOOK_ALIKE = 10 * 60_000
TURNS_LIVED_ON = 2

MSG_ID = re.compile(r"00000000-0000-4000-8000-([0-9a-f]{12})\Z")
FRAME = re.compile(
    r"<cross-session-message [^>]*>\n(.*)\n</cross-session-message>", re.S
)
URGENT = re.compile(r"^Urgent Message (\d+) from ", re.M)
COMMAND = re.compile(r"<command-name>(.*?)</command-name>", re.S)
COMMAND_ARGS = re.compile(r"<command-args>(.*?)</command-args>", re.S)
CONTEXT_START = "\n\n<roundup-context>\n"
DAEMON = "rupd"
CLAUDE = (None, "", "claude", "claude-code")

DROPPED = {
    "receiver gone": "receiver_gone",
    "not accepted": "not_accepted",
    "removed": "removed_by_user",
    "merged": "merged_into_another",
    "replaced": "replaced_by_newer",
}
SAME_AS_PREVIOUS = "repeat of last inbox entry"

AMBIGUOUS = {
    "too_recent": "accepted under an hour before this ran; it may still arrive",
    "still_waiting": "the Daemon still shows it waiting, and its Agent has started under two turns since",
    "receiver_stopped": "marked delivered, but its Agent started no turn after it",
    "receiver_removed": "no line found, and the Agent it was for is gone from the rail",
    "session_unknown": "no line found, and the Daemon keeps no session id for its Agent",
    "transcript_missing": "no line found, but a transcript of its Agent is no longer on disk",
    "transcript_unreadable": "no line found, but a transcript of its Agent has unreadable parts",
    "other_machine": "its Agent runs on another machine, and so does the transcript",
    "urgent_without_line": "an urgent Message goes in through a hook, and no hook line was found",
    "digest_without_line": "a digest marked delivered; the Daemon writes none when nothing is new",
    "slash_command": "typed as a slash command, which the transcript records in its own words",
    "dropped_but_taken": "the Daemon says dropped, but the model took it",
    "text_differs": "a line has its number but other words",
    "in_another_agents_session": "a line has its number and words, in another Agent's transcript",
    "given_again_on_restart": "the Daemon gave the order again at a restart; you may have asked",
    "same_words_several_orders": "several typed orders share these words, and the counts differ",
    "wake_overdue": "a timed wake is over an hour late and was never sent",
}


class Stop(Exception):
    """A reason to print no counts at all."""


def data_dir(env, platform):
    if env.get("ROUNDUP_DATA_DIR"):
        return env["ROUNDUP_DATA_DIR"]
    home = os.path.expanduser("~")
    if platform == "darwin":
        base = os.path.join(home, "Library", "Application Support")
    else:
        base = env.get("XDG_DATA_HOME") or os.path.join(home, ".local", "share")
    return os.path.join(base, "dev.roundup.app")


def claude_dir(env):
    return env.get("CLAUDE_CONFIG_DIR") or os.path.join(
        os.path.expanduser("~"), ".claude"
    )


def squeeze(text):
    return " ".join(text.split())


def digest_of(text):
    return hashlib.sha256(squeeze(text).encode("utf-8", "surrogatepass")).digest()


def stamp(path):
    """What changes when a file changes, or None when there is no file."""
    try:
        found = os.stat(path)
    except FileNotFoundError:
        return None
    return (found.st_ino, found.st_size, found.st_mtime_ns)


def open_and_read(path, read):
    """Runs `read` on a read-only connection that leaves no file behind.

    With a `-wal` file the database is in use, or was cut off, and `mode=ro` reads it beside the
    Daemon. Without one, `mode=ro` would create `-wal` and `-shm`, so the file is read as fixed
    bytes; a writer must create `-wal` first, so an unchanged file and still no `-wal` afterwards
    prove that nothing was written meanwhile.
    """
    name = "file:" + urllib.parse.quote(os.path.abspath(path)) + "?mode=ro"
    wal = path + "-wal"
    for _ in range(5):
        before = stamp(path)
        fixed = not os.path.exists(wal)
        db = sqlite3.connect(
            name + ("&immutable=1" if fixed else ""), uri=True, timeout=10
        )
        try:
            db.execute("BEGIN")
            result = read(db)
        except sqlite3.Error:
            if not fixed or (stamp(path) == before and not os.path.exists(wal)):
                raise
            continue
        finally:
            db.close()
        if not fixed or (stamp(path) == before and not os.path.exists(wal)):
            return result
    raise Stop("a Project database kept changing while it was read; run this again")


def check_schema(db, which):
    found = db.execute("PRAGMA user_version").fetchone()[0]
    if not OLDEST_SCHEMA <= found <= NEWEST_SCHEMA:
        raise Stop(
            f"{which} has schema {found}; this script knows {OLDEST_SCHEMA} to {NEWEST_SCHEMA}. "
            + (
                "Use the count.py that came with your roundup version."
                if found > NEWEST_SCHEMA
                else "Open that Project once in roundup, which updates it, then run this again."
            )
        )
    for table, columns in COLUMNS.items():
        there = {row[1] for row in db.execute(f"PRAGMA table_info({table})")}
        missing = set(columns.split()) - there
        if missing:
            raise Stop(f"{which} has no {table} ({', '.join(sorted(missing))})")


def read_rows(db, which):
    check_schema(db, which)
    db.row_factory = sqlite3.Row
    return {
        table: [
            dict(row)
            for row in db.execute(f"SELECT {', '.join(columns.split())} FROM {table}")
        ]
        for table, columns in COLUMNS.items()
    }


class Order:
    """One thing the Daemon accepted for one Agent."""

    def __init__(self, project, agent, kind, at, ids=(), texts=(), state="delivered"):
        self.project = project
        self.agent = agent
        self.kind = kind
        self.at = at
        self.ids = set(ids)
        self.texts = list(texts)
        self.state = state
        self.reason = None
        self.sender = None
        self.typed = False
        self.urgent = False
        self.loose = False
        self.given = 1
        self.takes = []
        self.odd = None
        self.odd_take = None
        self.outcome = None
        self.why = None


class Take:
    """One time a model was given a text. `sessions` holds each transcript that has its line: the
    one it happened in, and those it was copied to."""

    def __init__(self, session, at, text, number, path, line):
        self.sessions = {session}
        self.at = at
        self.text = text
        self.number = number
        self.path = path
        self.line = line


class Project:
    def __init__(self, label, folder, rows):
        self.label = label
        self.folder = folder
        self.nodes = {str(node["id"]): node for node in rows["nodes"]}
        self.sessions = collections.defaultdict(set)
        self.orders = []
        self.by_id = {}
        self.overdue = [
            row["due_at"] for row in rows["wakes"] if row["due_at"] is not None
        ]
        self._map_sessions(rows)
        self._read_orders(rows)

    def _map_sessions(self, rows):
        for agent, node in self.nodes.items():
            if node["conversation_id"]:
                self.sessions[agent].add(node["conversation_id"])
        for row in rows["message_inbox_last"]:
            if not row["session"].startswith("attempt:"):
                self.sessions[row["receiver"]].add(row["session"])
        for row in rows["closed_sources"]:
            self.sessions[str(row["agent"])].add(row["source"])

    def _read_orders(self, rows):
        messages = {row["id"]: row for row in rows["messages"]}
        firsts = self._instructions(rows, messages)
        urgent = {row["message_id"] for row in rows["message_urgent"]}
        restarts = {
            row["note"] for row in rows["message_restarts"] if row["note"] is not None
        }
        for number, row in messages.items():
            if number in firsts or row["to_id"] == "you":
                continue
            sender = json.loads(row["from_actor"])
            daemons = sender["kind"] == "ext" and sender["id"] == DAEMON
            kind = (
                "restart_prompt"
                if number in restarts
                else kind_of(sender, row, daemons)
            )
            order = Order(
                self,
                row["to_id"],
                kind,
                row["at"],
                [number],
                [row["body"]],
                row["status"],
            )
            order.reason = row["reason"]
            order.typed = number in restarts
            order.urgent = number in urgent
            order.loose = daemons and row["payload"] != '"Note"'
            order.sender = (sender["kind"], sender["id"], row["kind"], row["reply_to"])
            self._add(order)

    def _instructions(self, rows, messages):
        """Orders the Daemon keeps as Instruction deliveries: an Agent's first prompt and an order
        changed later. Returns the ids of the Messages that carried a first prompt, so that one
        order sent under several numbers stays one order."""
        carried = set()
        from_daemon = collections.defaultdict(list)
        for row in messages.values():
            sender = json.loads(row["from_actor"])
            if sender["kind"] == "ext" and sender["id"] == DAEMON:
                from_daemon[row["to_id"]].append(row)
        deliveries = collections.defaultdict(list)
        for row in sorted(rows["instruction_deliveries"], key=lambda row: row["id"]):
            deliveries[row["revision"], row["first"]].append(row)
        latest = 0
        for revision in sorted(
            rows["instruction_revisions"], key=lambda row: row["revision"]
        ):
            if revision["message"] is not None:
                latest = max(latest, messages.get(revision["message"], {}).get("at", 0))
                continue
            for first in (1, 0):
                tries = deliveries[revision["revision"], first]
                if not tries:
                    continue
                agent = revision["agent"]
                texts = [row["text"] for row in tries]
                ids = {row["message"] for row in tries if row["message"] in messages}
                if first:
                    ids |= {
                        row["id"]
                        for row in from_daemon[agent]
                        if any(same_but_context(row["body"], text) for text in texts)
                    }
                known = [row["started"] for row in tries if row["started"] is not None]
                known += [messages[number]["at"] for number in ids]
                at = min(known) if known else latest
                latest = max(latest, at)
                order = Order(
                    self,
                    agent,
                    "first_prompt" if first else "changed_order",
                    at,
                    ids,
                    texts,
                )
                order.state = {
                    "prepared": "pending",
                    "refused": "dropped",
                }.get(tries[-1]["state"], "delivered")
                order.typed = True
                order.given = len(
                    {row["attempt"] for row in tries if row["state"] == "submitted"}
                )
                carried |= ids
                self._add(order)
        return carried

    def _add(self, order):
        self.orders.append(order)
        for number in order.ids:
            self.by_id[number] = order


def kind_of(sender, row, daemons):
    if row["kind"] == "question":
        return "question"
    if daemons:
        if row["payload"].startswith('{"Digest"'):
            return "digest"
        return "wake" if row["body"].startswith("[wake]") else "daemon_note"
    return {
        "user": "your_message",
        "agent": "agent_message",
        "ext": "extension_message",
        "guest": "guest_message",
    }.get(sender["kind"], "other")


def same_but_context(body, text):
    return body == text or body.startswith(text + CONTEXT_START)


def when(record):
    value = record.get("timestamp")
    if not isinstance(value, str):
        return None
    try:
        return int(
            datetime.datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp()
            * 1000
        )
    except ValueError:
        return None


def words(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(
            part["text"]
            for part in content
            if isinstance(part, dict) and isinstance(part.get("text"), str)
        )
    return ""


class Transcripts:
    """Every take in the transcripts changed since `since`, with copies of one take dropped.

    A resume, a fork or an import copies earlier lines into a new file. The copy keeps the line's
    uuid, and its time when the uuid is new, so either one marks it.
    """

    def __init__(self, folder, since):
        self.present = set()
        self.damaged = set()
        self.turns = collections.defaultdict(list)
        self.numbered = []
        self.typed = []
        self.urgent = []
        self.unreadable = 0
        self.unreadable_lines = 0
        self.copies = 0
        self.read = 0
        self._seen = {}
        for path in self._files(folder):
            session = os.path.basename(path)[: -len(".jsonl")]
            self.present.add(session)
            try:
                if os.stat(path).st_mtime * 1000 < since:
                    continue
                self._read(path, session)
                self.read += 1
            except OSError:
                self.unreadable += 1
                self.damaged.add(session)

    def _files(self, folder):
        for bucket in sorted(os.scandir(folder), key=lambda entry: entry.name):
            try:
                names = sorted(os.listdir(bucket.path)) if bucket.is_dir() else []
            except OSError:
                self.unreadable += 1
                continue
            for name in names:
                if name.endswith(".jsonl"):
                    yield os.path.join(bucket.path, name)

    def _read(self, path, session):
        with open(path, "rb") as lines:
            for number, line in enumerate(lines, 1):
                if b'"user"' not in line and b'"attachment"' not in line:
                    continue
                try:
                    record = json.loads(line)
                    if not isinstance(record, dict):
                        raise ValueError
                except ValueError:
                    if line.endswith(b"\n"):
                        self.unreadable_lines += 1
                        self.damaged.add(session)
                    continue
                self._take(record, session, path, number)

    def _take(self, record, session, path, line):
        if record.get("isSidechain") or record.get("isCompactSummary"):
            return
        at = when(record)
        origin = record.get("origin")
        if record.get("type") == "user":
            message = record.get("message")
            text = words(message.get("content")) if isinstance(message, dict) else ""
            source = None
        elif record.get("type") == "attachment" and isinstance(
            record.get("attachment"), dict
        ):
            attachment = record["attachment"]
            if attachment.get("type") == "hook_additional_context":
                text = words_of_hook(attachment.get("content"))
                for number in map(int, URGENT.findall(text)):
                    take = Take(session, at, text, number, path, line)
                    self._keep(self.urgent, take, record, None, ("urgent", number))
                return
            if attachment.get("type") != "queued_command":
                return
            origin = origin or attachment.get("origin")
            text = words(attachment.get("prompt"))
            source = attachment.get("source_uuid")
        else:
            return
        if not text.strip() or at is None:
            return
        number = None
        if isinstance(origin, dict) and origin.get("kind") == "peer":
            found = MSG_ID.match(str(origin.get("msg_id")))
            if not found:
                return
            number = int(found.group(1), 16)
            framed = FRAME.search(text)
            text = framed.group(1) if framed else text
        self.turns[session].append(at)
        if number is not None:
            take = Take(session, at, text, number, path, line)
            self._keep(self.numbered, take, record, source, number)
            return
        command = COMMAND.search(text)
        if command:
            args = COMMAND_ARGS.search(text)
            text = command.group(1) + " " + (args.group(1) if args else "")
        take = Take(session, at, text, None, path, line)
        self._keep(self.typed, take, record, source, digest_of(text))

    def _keep(self, takes, take, record, source, what):
        marks = [("line", record.get("uuid")), ("arrival", source), ("time", take.at)]
        keys = [(*mark, what) for mark in marks if mark[1] is not None]
        known = next((self._seen[key] for key in keys if key in self._seen), None)
        if known:
            known.sessions |= take.sessions
            self.copies += 1
        else:
            takes.append(take)
        for key in keys:
            self._seen.setdefault(key, known or take)


def words_of_hook(content):
    return (
        "\n".join(content)
        if isinstance(content, list) and all(isinstance(part, str) for part in content)
        else words(content)
    )


class Match:
    """Gives each take to the order it carried out."""

    def __init__(self, projects, transcripts):
        self.projects = projects
        self.transcripts = transcripts
        self.unmatched = 0
        self.owners = collections.defaultdict(set)
        for project in projects:
            for agent, sessions in project.sessions.items():
                for session in sessions:
                    self.owners[session].add((project, agent))
        self._numbered(transcripts.numbered)
        self._urgent(transcripts.urgent)
        self._typed(transcripts.typed)

    def _numbered(self, takes):
        left = [take for take in takes if not self._by_words(take)]
        for take in left:
            if not self._by_words(take) and not self._by_session(take):
                self.unmatched += 1

    def _owners(self, take):
        return {
            owner for session in take.sessions for owner in self.owners.get(session, ())
        }

    def _candidates(self, take):
        found = [p.by_id[take.number] for p in self.projects if take.number in p.by_id]
        return [order for order in found if take.at >= order.at - CLOCK_SLACK]

    def _by_words(self, take):
        said = squeeze(take.text)
        fits = [
            order
            for order in self._candidates(take)
            if any(squeeze(text) and squeeze(text) in said for text in order.texts)
        ]
        owners = self._owners(take)
        if owners:
            own = [order for order in fits if (order.project, order.agent) in owners]
            for order in fits if not own else []:
                order.odd = "in_another_agents_session"
                order.odd_take = take
            fits, elsewhere = own, fits
            if not fits:
                return bool(elsewhere)
        if len(fits) != 1:
            return False
        fits[0].takes.append(take)
        if not owners:
            for session in take.sessions:
                self.owners[session].add((fits[0].project, fits[0].agent))
                fits[0].project.sessions[fits[0].agent].add(session)
        return True

    def _by_session(self, take):
        """A digest's words may change between the Daemon's record and what it writes, so there the
        number in the Agent's own transcript is enough."""
        owners = self._owners(take)
        own = [o for o in self._candidates(take) if (o.project, o.agent) in owners]
        for order in own:
            if order.loose:
                order.takes.append(take)
            else:
                order.odd = "text_differs"
                order.odd_take = take
        return bool(own)

    def _urgent(self, takes):
        for take in takes:
            for order in self._candidates(take):
                if (order.project, order.agent) in self._owners(take):
                    order.takes.append(take)

    def _typed(self, takes):
        by_words = collections.defaultdict(list)
        by_session = collections.defaultdict(list)
        for take in takes:
            by_words[digest_of(take.text)].append(take)
            for session in take.sessions:
                by_session[session].append(take)
        groups = collections.defaultdict(list)
        for project in self.projects:
            for order in project.orders:
                if order.typed:
                    groups[project, order.agent, digest_of(order.texts[-1])].append(
                        order
                    )
                elif not order.takes and not order.loose:
                    self._typed_message(order, by_session)
        for (project, agent, _), orders in groups.items():
            self._typed_group(project, agent, orders, by_words, by_session)

    def _typed_group(self, project, agent, orders, by_words, by_session):
        first = min(order.at for order in orders) - CLOCK_SLACK
        hashes = {digest_of(text) for order in orders for text in order.texts}
        found = [take for key in hashes for take in by_words[key] if take.at >= first]
        own = [take for take in found if (project, agent) in self._owners(take)]
        numbered = any(order.takes for order in orders)
        if not own and not numbered:
            own = [take for take in found if not self._owners(take)][:1]
        if not own and not numbered:
            own = self._containing(project, agent, orders[0], by_session)[:1]
        own.sort(key=lambda take: take.at)
        if len(orders) == 1:
            orders[0].takes += own
            return
        for order, take in zip(orders, own):
            order.takes.append(take)
        odd = orders[len(own) :] or orders[: len(own) - len(orders)]
        for order in odd:
            order.odd = "same_words_several_orders"
            order.odd_take = order.takes[0] if order.takes else None

    def _containing(self, project, agent, order, by_session):
        wanted = [squeeze(text) for text in order.texts if squeeze(text)]
        return [
            take
            for session in sorted(project.sessions[agent])
            for take in by_session[session]
            if take.at >= order.at - CLOCK_SLACK
            and any(text in squeeze(take.text) for text in wanted)
        ]

    def _typed_message(self, order, by_session):
        """An Agent without an inbox gets its Messages typed under a `[from <name>]` line."""
        order.takes += [
            take
            for take in self._containing(order.project, order.agent, order, by_session)
            if "[from " in take.text
        ]


def judge(order, transcripts, now):
    """Sets the order's one outcome."""
    node = order.project.nodes.get(order.agent)
    if not order.agent.isdigit():
        return "not_counted", "not_for_an_agent"
    if node and node["engine"] not in CLAUDE:
        known = node["engine"] in ("codex", "opencode", "agy")
        return "not_counted", node["engine"] if known else "other_engine"
    takes = len(order.takes)
    if order.odd and (order.odd == "same_words_several_orders" or not takes):
        return "ambiguous", order.odd
    if takes and order.state == "dropped":
        return "ambiguous", "dropped_but_taken"
    if takes > 1:
        by_text = all(take.number is None for take in order.takes)
        if by_text and order.given >= takes:
            return "ambiguous", "given_again_on_restart"
        return "repeated", "by_words" if by_text else "by_number"
    if takes == 1:
        return "once", None
    if order.state == "dropped":
        return "dropped", DROPPED.get(
            order.reason, "other" if order.reason else "not_delivered"
        )
    if order.reason == SAME_AS_PREVIOUS:
        return "dropped", "same_as_previous"
    return not_taken(order, node, transcripts, now)


def not_taken(order, node, transcripts, now):
    if node and node["machine"]:
        return "ambiguous", "other_machine"
    if order.at > now - SETTLE:
        return "ambiguous", "too_recent"
    if order.state == "delivered":
        if order.urgent:
            return "ambiguous", "urgent_without_line"
        if order.kind == "digest":
            return "ambiguous", "digest_without_line"
    if order.typed and order.texts[-1].lstrip().startswith("/"):
        return "ambiguous", "slash_command"
    sessions = order.project.sessions[order.agent]
    if not node:
        return "ambiguous", "receiver_removed"
    if not sessions:
        return (
            "ambiguous",
            "still_waiting" if order.state == "pending" else "session_unknown",
        )
    if sessions - transcripts.present:
        return "ambiguous", "transcript_missing"
    if sessions & transcripts.damaged:
        return "ambiguous", "transcript_unreadable"
    turns = [at for session in sessions for at in transcripts.turns[session]]
    if order.state == "pending":
        lived_on = sum(at > order.at + SETTLE for at in turns) >= TURNS_LIVED_ON
        return (
            ("lost", "never_delivered") if lived_on else ("ambiguous", "still_waiting")
        )
    if any(at > order.at for at in turns):
        return "lost", "marked_delivered"
    return "ambiguous", "receiver_stopped"


def look_alikes(orders):
    """Orders taken once each, that repeat another order's sender, receiver and words within ten
    minutes: a person may have said it twice, or one send was accepted twice."""
    last = {}
    count = 0
    for order in sorted(orders, key=lambda order: order.at):
        if order.outcome != "once" or order.sender is None or order.loose:
            continue
        key = (order.project, order.agent, order.sender, digest_of(order.texts[0]))
        if key in last and order.at - last[key] <= LOOK_ALIKE:
            count += 1
        last[key] = order.at
    return count


def day(at):
    return datetime.datetime.fromtimestamp(at / 1000).date()


def tally(orders):
    outcome = collections.Counter(order.outcome for order in orders)
    return {
        "orders": len(orders),
        "taken_once": outcome["once"],
        "repeated": outcome["repeated"],
        "lost": outcome["lost"],
        "dropped_openly": outcome["dropped"],
        "ambiguous": outcome["ambiguous"],
        "not_counted": outcome["not_counted"],
    }


def reasons(orders, outcome):
    found = collections.Counter(
        order.why for order in orders if order.outcome == outcome
    )
    return dict(sorted(found.items()))


def listable(folder, name, variable):
    try:
        os.listdir(folder)
    except OSError as error:
        raise Stop(
            f"{name} cannot be read ({error.strerror}); set {variable} if it moved"
        ) from error


def count(data, claude, since, until, now, by_week=False):
    """The report as counts, and the orders behind it."""
    listable(
        os.path.join(data, "projects"), "roundup's data folder", "ROUNDUP_DATA_DIR"
    )
    folders = sorted(
        glob.glob(os.path.join(glob.escape(data), "projects", "*", "project.db"))
    )
    if not folders:
        raise Stop("roundup's data folder holds no Project database")
    logs = os.path.join(claude, "projects")
    listable(logs, "Claude Code's transcripts folder", "CLAUDE_CONFIG_DIR")
    projects = []
    untouched = 0
    for number, path in enumerate(folders, 1):
        changed = [
            os.stat(p).st_mtime for p in (path, path + "-wal") if os.path.exists(p)
        ]
        if max(changed) * 1000 < since:
            untouched += 1
            continue
        which = f"Project database {number} of {len(folders)}"
        try:
            rows = open_and_read(path, lambda db, which=which: read_rows(db, which))
        except sqlite3.Error as error:
            raise Stop(f"{which} cannot be read: {error}") from error
        projects.append(Project(number, os.path.dirname(path), rows))
    transcripts = Transcripts(logs, since)
    match = Match(projects, transcripts)
    orders = [
        o for project in projects for o in project.orders if since <= o.at < until
    ]
    for project in projects:
        for due in project.overdue:
            if since <= due < min(until, now - SETTLE):
                order = Order(project, "", "wake", due)
                order.outcome, order.why = "ambiguous", "wake_overdue"
                orders.append(order)
    for order in orders:
        if order.outcome is None:
            order.outcome, order.why = judge(order, transcripts, now)
    report = {
        "order_count": VERSION,
        "from": day(since).isoformat(),
        "to": day(min(until, now + 1) - 1).isoformat(),
        **tally(orders),
        "by_kind": {
            kind: tally([order for order in orders if order.kind == kind])
            for kind in sorted({order.kind for order in orders})
        },
        "repeated_by": reasons(orders, "repeated"),
        "lost_by": reasons(orders, "lost"),
        "dropped_by": reasons(orders, "dropped"),
        "ambiguous_by": reasons(orders, "ambiguous"),
        "not_counted_by": reasons(orders, "not_counted"),
        "same_words_twice": look_alikes(orders),
        "projects_read": len(projects),
        "projects_unchanged": untouched,
        "sessions_read": transcripts.read,
        "copied_lines_skipped": transcripts.copies,
        "lines_of_no_known_order": match.unmatched,
        "files_unreadable": transcripts.unreadable,
        "lines_unreadable": transcripts.unreadable_lines,
    }
    if by_week:
        weeks = collections.defaultdict(list)
        for order in orders:
            date = day(order.at)
            weeks[date - datetime.timedelta(days=date.weekday())].append(order)
        report["weeks"] = {
            week.isoformat(): tally(weeks[week]) for week in sorted(weeks)
        }
    return report, orders


COLUMN_NAMES = [
    ("orders", "orders"),
    ("taken_once", "once"),
    ("repeated", "REPEATED"),
    ("lost", "LOST"),
    ("dropped_openly", "dropped"),
    ("ambiguous", "unclear"),
    ("not_counted", "not read"),
]


def table(report):
    rows = [("all", report)] + list(report["by_kind"].items())
    rows += [
        ("week of " + week, counts) for week, counts in report.get("weeks", {}).items()
    ]
    lines = [f"Orders accepted {report['from']} to {report['to']}", ""]
    lines.append(" " * 20 + "".join(f"{name:>10}" for _, name in COLUMN_NAMES))
    for name, counts in rows:
        lines.append(
            f"{name:<20}" + "".join(f"{counts[key]:>10}" for key, _ in COLUMN_NAMES)
        )
    if report["ambiguous_by"]:
        lines += ["", "Unclear, so in neither REPEATED nor LOST:"]
        lines += [
            f"{n:>6}  {AMBIGUOUS[why]}" for why, n in report["ambiguous_by"].items()
        ]
    if report["not_counted_by"]:
        lines += ["", "Not read (no transcript this script can read):"]
        lines += [f"{n:>6}  {why}" for why, n in report["not_counted_by"].items()]
    lines += [
        "",
        f"Read {report['sessions_read']} transcripts and {report['projects_read']} Projects; "
        f"{report['files_unreadable']} files and {report['lines_unreadable']} lines "
        "could not be read.",
    ]
    return "\n".join(lines)


def explain(orders):
    lines = [
        "FOR YOUR EYES ONLY. Do not paste this part: it holds folder names and paths.",
        "",
    ]
    shown = [
        order for order in orders if order.outcome in ("repeated", "lost", "ambiguous")
    ]
    for order in sorted(
        shown,
        key=lambda order: (
            order.outcome != "repeated",
            order.outcome != "lost",
            order.at,
        ),
    ):
        said = datetime.datetime.fromtimestamp(order.at / 1000).isoformat(
            " ", "seconds"
        )
        numbers = ", ".join(str(number) for number in sorted(order.ids)) or "none"
        lines.append(f"{order.outcome} ({order.why})  {order.kind}  {said}")
        lines.append(f"  record: {os.path.join(order.project.folder, 'project.db')}")
        lines.append(f"  for Agent {order.agent or '?'}, Message {numbers}")
        takes = order.takes or ([order.odd_take] if order.odd_take else [])
        lines += [f"  line: {take.path}:{take.line}" for take in takes]
        if not takes:
            lines += [
                f"  session read: {s}"
                for s in sorted(order.project.sessions[order.agent])
            ]
    if not shown:
        lines.append("Nothing repeated, lost or unclear.")
    return "\n".join(lines)


def start_of(value):
    try:
        date = datetime.datetime.strptime(value, "%Y-%m-%d")
    except ValueError as error:
        raise argparse.ArgumentTypeError("write a date as 2026-01-31") from error
    return int(date.timestamp() * 1000)


def end_of(value):
    after = datetime.datetime.fromtimestamp(
        start_of(value) / 1000
    ) + datetime.timedelta(days=1)
    return int(after.timestamp() * 1000)


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--since", type=start_of, help="first day, as 2026-01-31 (default: 7 days ago)"
    )
    parser.add_argument("--until", type=end_of, help="last day (default: today)")
    parser.add_argument(
        "--by-week", action="store_true", help="add a row for each week"
    )
    parser.add_argument(
        "--explain",
        action="store_true",
        help="print where each one is; for you, never to paste",
    )
    args = parser.parse_args(argv)
    now = int(time.time() * 1000)
    week_ago = datetime.datetime.now() - datetime.timedelta(days=7)
    since = (
        args.since
        if args.since is not None
        else start_of(week_ago.strftime("%Y-%m-%d"))
    )
    until = args.until if args.until is not None else now + 1
    if since >= until:
        parser.error("--since is after --until")
    try:
        report, orders = count(
            data_dir(os.environ, sys.platform),
            claude_dir(os.environ),
            since,
            until,
            now,
            args.by_week,
        )
    except Stop as stop:
        print(f"No counts: {stop}", file=sys.stderr)
        return 1
    if args.explain:
        print(explain(orders))
        return 0
    print(table(report))
    print("\nPaste back this one line; it holds counts and dates only:")
    print(json.dumps(report, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
