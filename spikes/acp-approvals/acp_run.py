#!/usr/bin/env python3
"""ACP client driver: speaks line-delimited JSON-RPC over stdio pipes to `opencode acp`.

Every raw line both directions is appended to runs/<name>.raw with a direction tag and
epoch time; every parsed message to runs/<name>.jsonl. The parent's stdin/stdout are
subprocess pipes by construction, so no keystroke relay exists; we record the child's
controlling terminal as extra evidence.

Usage: acp_run.py <name> <task> [answer_delay_s]
  tasks: ready | touch_allow | touch_reject | touch_hold_then_allow
"""
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RUNS = os.path.join(HERE, "runs")
PROJ = os.environ.get("ACP_SPIKE_PROJ")  # throwaway project dir, set per run
CONFIG = json.dumps({"permission": {"edit": "ask", "bash": "ask"}})

PROMPTS = {
    "ready": "Reply with the single word ready. Do not run any tool.",
    "touch_allow": 'Create a file named spike.txt in the current directory containing the word hi, by running a shell command (touch). Then reply done.',
    "touch_reject": 'Create a file named spike.txt in the current directory containing the word hi, by running a shell command (touch). Then reply done.',
    "touch_hold_then_allow": 'Create a file named spike.txt in the current directory containing the word hi, by running a shell command (touch). Then reply done.',
}


class Acp:
    def __init__(self, name):
        os.makedirs(RUNS, exist_ok=True)
        self.raw = open(os.path.join(RUNS, f"{name}.raw"), "a")
        self.jsl = open(os.path.join(RUNS, f"{name}.jsonl"), "a")
        self.name = name
        self.next_id = 1
        self.pending = {}  # id -> future-ish dict for responses
        self.requests = []  # inbound requests awaiting an answer
        env = dict(os.environ)
        env["OPENCODE_CONFIG_CONTENT"] = CONFIG
        env.pop("TERM", None)  # not a terminal session
        self.proc = subprocess.Popen(
            ["opencode", "acp"],
            cwd=PROJ,
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        self.log_raw("meta", {"child_tty": subprocess.run(
            ["ps", "-o", "tty=", "-p", str(self.proc.pid)],
            capture_output=True, text=True).stdout.strip()})
        # stderr reader thread
        import threading
        self.err_thread_stop = False
        self.err_thread = threading.Thread(target=self.pump_err, daemon=True)
        self.err_thread.start()

    def ts(self):
        return round(time.time(), 3)

    def log_raw(self, direction, obj):
        self.raw.write(f"{self.ts()} {direction} {json.dumps(obj, ensure_ascii=False)}\n")
        self.raw.flush()

    def log_jsl(self, direction, obj):
        self.jsl.write(f"{self.ts()} {direction} {json.dumps(obj, ensure_ascii=False)}\n")
        self.jsl.flush()

    def pump_err(self):
        while not self.err_thread_stop:
            line = self.proc.stderr.readline()
            if not line:
                return
            self.log_raw("stderr", {"line": line.decode(errors="replace").rstrip()})

    def send(self, obj):
        data = (json.dumps(obj, ensure_ascii=False) + "\n").encode()
        self.proc.stdin.write(data)
        self.proc.stdin.flush()
        self.log_raw("->", obj)
        self.log_jsl("->", obj)

    def request(self, method, params):
        i = self.next_id
        self.next_id += 1
        self.send({"jsonrpc": "2.0", "id": i, "method": method, "params": params})
        return i

    def read_line(self):
        line = self.proc.stdout.readline()
        if not line:
            raise EOFError(f"{self.name}: agent stdout closed")
        text = line.decode(errors="replace").rstrip("\n")
        self.log_raw("<-", {"text": text})
        try:
            obj = json.loads(text)
        except json.JSONDecodeError:
            self.log_jsl("<-", {"unparsed": text})
            return None
        self.log_jsl("<-", obj)
        return obj

    def wait_response(self, req_id, timeout=120):
        """Pump messages until the response for req_id arrives. Answers scripted
        permission requests on the way."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            obj = self.read_line()
            if obj is None:
                continue
            if obj.get("id") == req_id and ("result" in obj or "error" in obj):
                return obj
            if obj.get("method") is not None and obj.get("id") is not None:
                self.handle_request(obj)
            elif obj.get("method") is not None:
                pass  # notification; already logged
        raise TimeoutError(f"{self.name}: no response for request {req_id} in {timeout}s")

    def handle_request(self, obj):
        method = obj.get("method")
        if method == "session/request_permission":
            params = obj.get("params", {})
            self.log_raw("perm", {"arrived": self.ts(), "id": obj.get("id"),
                                  "params": params})
            self.log_jsl("perm-request", {"id": obj.get("id"), "params": params})
            answer = self.permission_answer(obj)
            self.log_raw("perm", {"answered": self.ts(), "id": obj.get("id"),
                                  "answer": answer})
            self.send({"jsonrpc": "2.0", "id": obj.get("id"), "result": answer})
        elif method == "fs/read_text_file" or method == "fs/write_text_file":
            self.log_jsl("agent-fs-request", {"id": obj.get("id"), "method": method,
                                              "params": obj.get("params")})
            self.send({"jsonrpc": "2.0", "id": obj.get("id"),
                       "error": {"code": -32601, "message": "fs capability not advertised"}})
        else:
            self.log_jsl("unknown-request", {"id": obj.get("id"), "method": method})
            self.send({"jsonrpc": "2.0", "id": obj.get("id"),
                       "error": {"code": -32601, "message": "method not found"}})

    def permission_answer(self, obj):
        task = self.task
        params = obj.get("params", {})
        options = params.get("options", [])
        allow = next((o for o in options if o.get("kind", "").startswith("allow")), None)
        reject = next((o for o in options if o.get("kind", "").startswith("reject")), None)
        if task == "touch_reject":
            assert reject is not None, f"no reject option in {options}"
            return {"outcome": {"outcome": "selected", "optionId": reject["optionId"]}}
        # allow tasks
        assert allow is not None, f"no allow option in {options}"
        if task == "touch_hold_then_allow" and not getattr(self, "_held", False):
            self._held = True
            delay = float(os.environ.get("ACP_HOLD_S", "8"))
            self.log_jsl("hold", {"seconds": delay})
            time.sleep(delay)
        return {"outcome": {"outcome": "selected", "optionId": allow["optionId"]}}

    def run(self, task):
        self.task = task
        i = self.request("initialize", {
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": {"name": "acp-approval-spike", "version": "0.1"},
        })
        self.init_result = self.wait_response(i, 60).get("result")
        i = self.request("session/new", {"cwd": PROJ, "mcpServers": []})
        r = self.wait_response(i, 60).get("result", {})
        self.session_id = r.get("sessionId")
        i = self.request("session/prompt", {
            "sessionId": self.session_id,
            "prompt": [{"type": "text", "text": PROMPTS[task]}],
        })
        r = self.wait_response(i, 240)
        self.stop = r.get("result", {}).get("stopReason")
        self.log_jsl("turn-end", {"stopReason": self.stop})
        return self.stop

    def close(self):
        self.err_thread_stop = True
        try:
            self.proc.stdin.close()
        except Exception:
            pass
        try:
            self.proc.terminate()
        except Exception:
            pass
        try:
            self.proc.wait(10)
        except Exception:
            self.proc.kill()


def main():
    name, task = sys.argv[1], sys.argv[2]
    if not PROJ:
        print("set ACP_SPIKE_PROJ", file=sys.stderr)
        sys.exit(2)
    t0 = time.time()
    a = Acp(name)
    exit_code = 0
    try:
        stop = a.run(task)
        print(f"{name}: stop={stop} in {round(time.time()-t0,1)}s")
    finally:
        a.close()
        # child exit evidence
        print(f"{name}: child exited rc={a.proc.returncode}")
    if exit_code:
        sys.exit(exit_code)


if __name__ == "__main__":
    main()
