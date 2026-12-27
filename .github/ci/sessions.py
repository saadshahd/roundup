import json
import os
import re
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time

KEYS = 150
ROUNDS = 3
ECHO_WAIT_S = 0.5
CALL_WAIT_S = 30
MEASURED_IDLE_S = 10
MB = {'KB': 1 / 1024, 'MB': 1, 'GB': 1024}
CONTROL, CREDIT = 0, 1
DISPLAY = {'cell': [0, 0]}
ECHOES = 'stty raw -echo; exec cat'
FILLED = f'seq -w 1 3000; {ECHOES}'
FLOODS = 'exec yes roundup-flood'


class Session:
    def __init__(self, name, home):
        self.home = home
        self.process = subprocess.Popen(['herdr-core', 'connect', '--session', name], env=os.environ | {'HOME': home},
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.writing = threading.Lock()
        self.answered = threading.Condition()
        self.answers = {}
        self.outputs = {}
        self.calls = 0
        hello = {'jsonrpc': '2.0', 'id': 0, 'method': 'hello', 'params': {'generation': 1, 'framed': True}}
        self.write(json.dumps(hello).encode() + b'\n')
        self.process.stdout.readline()
        threading.Thread(target=self.read, daemon=True).start()

    def write(self, data):
        with self.writing:
            self.process.stdin.write(data)
            self.process.stdin.flush()

    def send(self, channel, kind, body):
        self.write(struct.pack('<IBI', channel, kind, len(body)) + body)

    def read(self):
        source = self.process.stdout
        while len(head := source.read(9)) == 9:
            channel, kind, length = struct.unpack('<IBI', head)
            body = source.read(length)
            if channel == CONTROL:
                self.answer(json.loads(body))
            elif kind == 0:
                self.outputs.get(channel, len)(body)
                self.credit(channel, length)

    def credit(self, channel, length):
        try:
            self.send(channel, CREDIT, struct.pack('<I', length))
        except (BrokenPipeError, ValueError):
            return

    def answer(self, message):
        with self.answered:
            self.answers[message.get('id')] = message
            self.answered.notify_all()

    def call(self, method, **params):
        self.calls += 1
        number = self.calls
        self.send(CONTROL, 0, json.dumps({'jsonrpc': '2.0', 'id': number, 'method': method, 'params': params}).encode())
        with self.answered:
            if not self.answered.wait_for(lambda: number in self.answers, CALL_WAIT_S):
                raise TimeoutError(method)
            message = self.answers.pop(number)
        if 'error' in message:
            raise RuntimeError(f'{method}: {message["error"]}')
        return message['result']

    def run(self, command):
        size = {'cols': 100, 'rows': 40}
        started = self.call('terminal.run', argv=['/bin/sh', '-c', command], cwd=self.home, display=DISPLAY, size=size,
                            env={'TERM': 'xterm-256color', 'PATH': '/usr/bin:/bin'})
        return self.call('terminal.attach', terminal=started['address'], history=0, display=DISPLAY, **size)['channel']

    def processes(self):
        status = self.call('server.status')
        return [self.process.pid, status['pid'], *(holder['pid'] for holder in status['holders'])]


def stop(session, name):
    session.process.kill()
    session.process.wait()
    subprocess.run(['herdr-core', 'server', 'stop'], env=os.environ | {'HOME': session.home, 'HC_SESSION': name},
                   stdout=subprocess.DEVNULL, check=False, timeout=CALL_WAIT_S)


def footprint_mb(pid):
    printed = subprocess.run(['sudo', 'footprint', str(pid)], stdout=subprocess.PIPE, text=True, check=True).stdout
    value, unit = re.search(r'Footprint:\s+([\d.]+)\s+(KB|MB|GB)', printed).groups()
    return float(value) * MB[unit]


def cpu_s(pids):
    times = subprocess.run(['ps', '-o', 'time=', '-p', ','.join(map(str, pids))], stdout=subprocess.PIPE, text=True, check=True).stdout
    return sum(sum(float(part) * 60 ** place for place, part in enumerate(reversed(line.split(':')))) for line in times.split())


def cores(pids, work):
    began, used = time.monotonic(), cpu_s(pids)
    result = work()
    return result, round((cpu_s(pids) - used) / (time.monotonic() - began), 3)


def type_keys(session, channel):
    echoed = threading.Event()
    session.outputs[channel] = lambda _: echoed.set()
    delays = []
    for key in range(KEYS):
        echoed.clear()
        pressed = time.perf_counter()
        session.send(channel, 0, bytes([97 + key % 26]))
        if echoed.wait(ECHO_WAIT_S):
            delays.append((time.perf_counter() - pressed) * 1000)
        else:
            time.sleep(1)
        time.sleep(0.03)
    return delays


def spread(values):
    if len(values) < 2:
        return {}
    cuts = statistics.quantiles(values, n=20, method='inclusive')
    return {'p50': round(cuts[9], 2), 'p95': round(cuts[18], 2), 'max': round(max(values), 2)}


def measured(apart, terminals, opened, name, home):
    connecting = []

    def place(number):
        if not opened or apart:
            own = f'{name}-{number}'
            began = time.perf_counter()
            opened[own] = Session(own, home)
            connecting.append((time.perf_counter() - began) * 1000)
        return next(reversed(opened.values()))

    began = time.monotonic()
    for number in range(terminals):
        typed = place(number)
        channel = typed.run(FILLED)
    made = time.monotonic() - began
    time.sleep(4)
    pids = [pid for session in opened.values() for pid in session.processes()]
    _, idle = cores(pids, lambda: time.sleep(MEASURED_IDLE_S))
    footprints = [footprint_mb(pid) for pid in pids]

    flooding = place(terminals)
    read = []
    flooding.outputs[flooding.run(FLOODS)] = lambda body: read.append(len(body))
    time.sleep(2)
    flooded = [pid for session in {typed, flooding} for pid in session.processes()]
    before, began = sum(read), time.monotonic()
    delays, busy = cores(flooded, lambda: type_keys(typed, channel))
    return {
        'shape': 'apart' if apart else 'shared', 'terminals': terminals, 'processes': len(pids),
        'footprint_mb': round(sum(footprints), 1), 'idle_cores': idle, 'made_s': round(made, 2), 'connect_ms': spread(connecting),
        'echo_ms': spread(delays), 'echoes': len(delays), 'dropped': KEYS - len(delays), 'flood_cores': busy,
        'flood_mb_s': round((sum(read) - before) / (time.monotonic() - began) / 1e6, 2), 'load': round(os.getloadavg()[0], 1),
    }


def reading(apart, terminals):
    home = tempfile.mkdtemp(prefix='cs-', dir='/tmp')
    opened = {}
    try:
        return measured(apart, terminals, opened, os.path.basename(home), home)
    finally:
        for name, session in opened.items():
            stop(session, name)
        shutil.rmtree(home, ignore_errors=True)


def main():
    for _ in range(ROUNDS):
        for terminals in map(int, sys.argv[1:]):
            for apart in (False, True):
                print(json.dumps(reading(apart, terminals)), flush=True)
    return 0


if __name__ == '__main__':
    sys.exit(main())
