"""Plays an agent program inside a headless herdr server and reads the status its API reports."""

import json
import subprocess
import threading
import time
from pathlib import Path

MARKS = {"blocked": "needs-you", "working": "working", "idle": "done", "done": "done"}
POLL = 0.05


class App:
    """`integration` True adds herdr's own optional integration; False is its default setup."""

    def __init__(self, binary, root: Path, env: dict, integration=False):
        self.binary, self.root, self.integration = str(binary), root, integration
        self.env = {k: v for k, v in env.items() if not k.startswith("HERDR_")} | {
            "HOME": str(root / "home"),
            "XDG_CONFIG_HOME": str(root / "home/.config"),
            "XDG_RUNTIME_DIR": str(root),
            "SHELL": "/bin/bash",
        }
        self.marks, self.running = [], True

    def _cli(self, *args, check=True):
        done = subprocess.run(
            [self.binary, *args], env=self.env, capture_output=True, text=True, timeout=60
        )
        if check and done.returncode:
            raise RuntimeError(f"herdr {' '.join(args)}: {done.stdout}{done.stderr}")
        return done.stdout

    def start(self, agent, cwd: Path, program: Path):
        """herdr finds a program by its usual name, so the one under test goes first on PATH."""
        shims = self.root / "shims"
        shims.mkdir()
        (shims / agent.COMMAND).symlink_to(program)
        self.env["PATH"] = f"{shims}:{self.env['PATH']}"
        (self.root / "home/.bashrc").write_text(f'export PATH="{shims}:$PATH" PS1="$ "\n')
        if self.integration:
            self._cli("integration", "install",
                      getattr(agent, "HERDR_INTEGRATION", agent.HERDR_KIND))
        log = open(self.root / "herdr.log", "wb")
        self.server = subprocess.Popen(
            [self.binary, "server"], cwd=cwd, env=self.env, stdout=log, stderr=log
        )
        deadline = time.time() + 20
        while True:
            try:
                made = json.loads(self._cli("workspace", "create", "--cwd", str(cwd)))
                break
            except (RuntimeError, ValueError):
                if time.time() > deadline:
                    raise
                time.sleep(0.2)
        self.pane = made["result"]["root_pane"]["pane_id"]
        threading.Thread(target=self._watch, daemon=True).start()
        time.sleep(0.5)
        self._cli("agent", "start", "bench", "--kind", agent.HERDR_KIND, "--pane", self.pane,
                  "--timeout", "60000", check=False)

    def _watch(self):
        last = None
        while self.running:
            try:
                pane = json.loads(self._cli("pane", "get", self.pane))["result"]["pane"]
            except (RuntimeError, ValueError, subprocess.TimeoutExpired):
                time.sleep(POLL)
                continue
            own = pane.get("agent_status")
            if own != last:
                self.marks.append(
                    {"t": time.time(), "mark": MARKS.get(own, "unknown"), "own": own, "label": ""}
                )
                last = own
            time.sleep(POLL)

    def write(self, data: bytes):
        self._cli("pane", "send-text", self.pane, data.decode())

    def resize(self, cols: int, rows: int):
        raise RuntimeError("a headless herdr server has no window to resize")

    def screen(self) -> str:
        return self._cli("pane", "read", self.pane, "--source", "visible")

    def timeline(self):
        return list(self.marks)

    def stop(self):
        self.running = False
        self._cli("server", "stop", check=False)
        if hasattr(self, "server"):
            try:
                self.server.wait(10)
            except subprocess.TimeoutExpired:
                self.server.kill()
