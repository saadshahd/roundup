"""Plays an agent program inside a headless roundup Daemon and reads the Status it publishes."""

import base64
import json
import os
import shutil
import socket
import subprocess
import threading
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
MARKS = {
    "needs-you": "needs-you",
    "working": "working",
    "idle": "done",
    "done": "done",
    "blocked": "done",
    "error": "error",
}
CANNOT = {
    "claude": {"trust-folder": "roundup trusts the folder before it starts Claude Code"},
    "agy": {"trust-folder": "roundup trusts the folder before it starts agy"},
}


class App:
    """`bin_dir` holds the `rup` and `rupd` under test, so an old commit plays the same way."""

    def __init__(self, bin_dir, root: Path, env: dict):
        self.bin_dir, self.root, self.env = Path(bin_dir), root, env
        self.marks, self.lines, self.answers = [], 0, {}
        self.answered = threading.Condition()

    def start(self, agent, cwd: Path, program: Path):
        home = self.root / "home"
        socket_path = self.root / "rupd.sock"
        sidecar = self.root / "sidecar"
        subprocess.run(
            ["bash", REPO / "tools/sidecar/bundle.sh", sidecar, "--local-node"], check=True
        )
        missing = str(self.root / "not-installed")
        env = {k: v for k, v in self.env.items() if not k.startswith(("ROUNDUP_", "RUPD_"))} | {
            "HOME": str(home),
            "PATH": f"{self.bin_dir}:{self.env['PATH']}",
            "RUPD_SOCKET": str(socket_path),
            "RUPQ_DIR": str(self.root / "rupq"),
            "RUPD_CORE_SESSION": f"b{os.getpid():x}",
            "ROUNDUP_DATA_DIR": str(self.root / "data"),
            "ROUNDUP_RUP_BIN": str(self.bin_dir / "rup"),
            "ROUNDUP_SIDECAR_DIR": str(sidecar),
            "ROUNDUP_AGY_DIR": str(self.root),
            **{f"ROUNDUP_{n}_BIN": missing for n in ("CLAUDE", "CODEX", "OPENCODE", "AGY")},
            f"ROUNDUP_{agent.ROUNDUP_BIN}_BIN": str(program),
        }
        self.launch = {"args": [self.bin_dir / "rupd", cwd, "--attached"], "cwd": cwd, "env": env}
        self._open()
        node = self._call(
            "agent.spawn",
            {"cwd": str(cwd), "prompt": None, "name": "bench", "engine": agent.ROUNDUP_ENGINE},
        )
        self.id = node["id"]
        if not self.timeline():
            self._mark(self.id, node["status"])
        deadline = time.time() + 20
        while not (terminal := self._terminal()):
            if time.time() > deadline:
                raise RuntimeError("the Agent got no Terminal")
            time.sleep(0.1)
        self.terminal = terminal

    def _open(self):
        log = open(self.root / "rupd.log", "ab")
        self.daemon = subprocess.Popen(**self.launch, stdin=subprocess.PIPE, stdout=log, stderr=log)
        deadline = time.time() + 20
        while True:
            try:
                self.conn = socket.socket(socket.AF_UNIX)
                self.conn.connect(self.launch["env"]["RUPD_SOCKET"])
                break
            except OSError:
                self.conn.close()
                if time.time() > deadline or self.daemon.poll() is not None:
                    raise RuntimeError(f"rupd did not start; see {log.name}")
                time.sleep(0.05)
        threading.Thread(target=self._read, args=(self.conn,), daemon=True).start()
        self._call("events.subscribe", {"names": ["agent.status"]})

    def _close(self):
        self.daemon.terminate()
        try:
            self.daemon.wait(10)
        except subprocess.TimeoutExpired:
            self.daemon.kill()
            self.daemon.wait()

    def reopen(self, closed: float):
        """Ends the Daemon while the program runs on, and starts it again `closed` seconds later."""
        self._close()
        self.conn.close()
        time.sleep(closed)
        self._open()
        node = self._node()
        self._mark(self.id, node["status"])
        self.terminal = self._terminal()

    def _mark(self, ident, status):
        self.marks.append({"t": time.time(), "mark": MARKS[status["kind"]], "own": status["kind"],
                           "label": status["label"], "id": ident})

    def _node(self):
        return next(node for node in self._call("rail.tree", None) if node["id"] == self.id)

    def _terminal(self):
        node = self._node()
        return node.get("terminal") or node.get("terminal_id") or node.get("terminalId")

    def _read(self, conn):
        for line in conn.makefile("rb"):
            try:
                frame = json.loads(line)
            except ValueError:
                continue
            if frame.get("method") == "event":
                event = frame["params"]
                if event.get("name") == "agent.status":
                    self._mark(event["data"]["id"], event["data"]["status"])
            elif "id" in frame:
                with self.answered:
                    self.answers[frame["id"]] = frame
                    self.answered.notify_all()

    def _call(self, method, params):
        with self.answered:
            self.lines += 1
            ident = self.lines
            request = {"jsonrpc": "2.0", "id": ident, "method": method, "params": params}
            self.conn.sendall((json.dumps(request) + "\n").encode())
            if not self.answered.wait_for(lambda: ident in self.answers, timeout=30):
                raise RuntimeError(f"{method} got no answer")
            frame = self.answers.pop(ident)
        if "error" in frame:
            raise RuntimeError(f"{method}: {frame['error']}")
        return frame["result"]

    def write(self, data: bytes):
        encoded = base64.b64encode(data).decode()
        self._call("terminal.write", {"id": self.terminal, "data": encoded})

    def resize(self, cols: int, rows: int):
        self._call("terminal.resize", {"id": self.terminal, "cols": cols, "rows": rows})

    def screen(self) -> str:
        return "\n".join(self._call("terminal.screen", {"id": self.terminal})["lines"])

    def timeline(self):
        return [m for m in self.marks if m["id"] == self.id]

    def stop(self):
        try:
            self._call("agent.stop", {"id": self.id})
        except (RuntimeError, OSError, AttributeError):
            pass
        if hasattr(self, "daemon"):
            self._close()

    @staticmethod
    def version(bin_dir):
        found = shutil.which("rup", path=str(bin_dir))
        return subprocess.run([found, "--version"], capture_output=True, text=True).stdout.strip()
