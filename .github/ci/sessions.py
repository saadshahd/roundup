import glob
import json
import os
import pty
import pwd
import re
import shutil
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time

KEYS = 40
ROUNDS = 3
STARTS = 6
PLACES = 4
ECHO_WAIT_S = 0.5
CALL_WAIT_S = 30
MB = {'KB': 1 / 1024, 'MB': 1, 'GB': 1024}
CONTROL, CREDIT = 0, 1
DISPLAY = {'cell': [0, 0]}
ECHOES = 'stty raw -echo; exec cat'
FILLED = f'seq -w 1 3000; {ECHOES}'
FLOODS = 'exec yes roundup-flood'
STATE = '.local/state/herdr-core'
SHELL = pwd.getpwuid(os.getuid()).pw_shell
OVER_SSH = {'SSH_CONNECTION': '127.0.0.1 1 127.0.0.1 22'}
STAMPS = {'.zshenv': 'login-began', '.bash_profile': 'login-began', '.zlogin': 'login-ended'}
STEPS = ['start.lock', 'login-began', 'login-ended', 'core.lock', 'core.json', 'socket']


class Session:
    def __init__(self, name, home, **env):
        self.name, self.home = name, home
        self.peer = self.source = None
        try:
            self.open()
        except (FileNotFoundError, ConnectionRefusedError):
            connected(name, home, self.open, **env)
        self.writing = threading.Lock()
        self.answered = threading.Condition()
        self.answers = {}
        self.outputs = {}
        self.calls = 0
        threading.Thread(target=self.read, daemon=True).start()

    def open(self):
        self.peer = socket.socket(socket.AF_UNIX)
        self.peer.connect(socket_of(self.home, self.name))
        self.peer.sendall(hello(True))
        self.source = self.peer.makefile('rb')
        self.source.readline()

    def write(self, data):
        with self.writing:
            self.peer.sendall(data)

    def close(self):
        try:
            self.peer.shutdown(socket.SHUT_RDWR)
        except OSError:
            return

    def send(self, channel, kind, body):
        self.write(struct.pack('<IBI', channel, kind, len(body)) + body)

    def read(self):
        source = self.source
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
        except OSError:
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
        return [('server', status['pid']), *(('holder', holder['pid']) for holder in status['holders'])]

    def stop(self):
        try:
            self.call('server.stop')
        except (OSError, RuntimeError, TimeoutError) as error:
            print(f'{self.name} did not stop: {error}', file=sys.stderr)
        self.close()


def socket_of(home, name):
    return f'{home}/{STATE}/{name}/{name}.sock'


def connected(name, home, work, **env):
    with subprocess.Popen(['herdr-core', 'connect', '--session', name],
                          env={'PATH': os.environ['PATH'], 'HOME': home} | env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
        process.stdin.write(hello(True))
        process.stdin.flush()
        process.stdout.readline()
        work()
        process.kill()


def hello(framed):
    params = {'generation': 1, 'framed': framed}
    return json.dumps({'jsonrpc': '2.0', 'id': 0, 'method': 'hello', 'params': params}).encode() + b'\n'


def milliseconds(work):
    began = time.perf_counter()
    result = work()
    return result, (time.perf_counter() - began) * 1000


def spread(values):
    if len(values) < 2:
        return {}
    cuts = statistics.quantiles(values, n=20, method='inclusive')
    return {'p50': round(cuts[9], 2), 'p95': round(cuts[18], 2), 'max': round(max(values), 2)}


def footprint_mb(pid):
    if sys.platform != 'darwin':
        with open(f'/proc/{pid}/smaps_rollup') as rollup:
            return int(re.search(r'^Pss:\s+(\d+)', rollup.read(), re.M).group(1)) / 1024
    printed = subprocess.run(['sudo', 'footprint', str(pid)], stdout=subprocess.PIPE, text=True, check=True).stdout
    value, unit = re.search(r'Footprint:\s+([\d.]+)\s+(KB|MB|GB)', printed).groups()
    return float(value) * MB[unit]


def footprints(sessions):
    held = {}
    for session in sessions:
        for role, pid in session.processes():
            held.setdefault(role, []).append(footprint_mb(pid))
    return {role: {'processes': len(sizes), 'mb_each': round(statistics.mean(sizes), 2), 'mb': round(sum(sizes), 1)}
            for role, sizes in held.items()}


def say(reading, **values):
    print(json.dumps({'reading': reading} | values), flush=True)


def greeted(path):
    with socket.socket(socket.AF_UNIX) as peer:
        peer.connect(path)
        peer.sendall(hello(False))
        return peer.makefile('rb').readline()


def when_made(home, name, began):
    folder = f'{home}/{STATE}/{name}'
    paths = {step: f'{home}/{step}' if step.startswith('login') else f'{folder}/{step}' for step in STEPS}
    paths['socket'] = socket_of(home, name)
    return {step: (os.stat(path).st_mtime - began) * 1000 for step, path in paths.items() if os.path.exists(path)}


def started(home, name, **env):
    for stamp in glob.glob(f'{home}/login-*'):
        os.remove(stamp)
    began = time.time()
    session, answered = milliseconds(lambda: Session(name, home, **env))
    return session, when_made(home, name, began) | {'answered': answered}


def start_steps(home):
    for file, stamp in STAMPS.items():
        with open(f'{home}/{file}', 'w') as profile:
            profile.write(f': > "$HOME/{stamp}"\n')
    seen = {}

    def note(kind, timed):
        seen.setdefault(kind, []).append(timed[1])
        return timed[0]

    env = {'PATH': '/usr/bin:/bin', 'HOME': home}
    for turn in range(STARTS):
        note('run --version', milliseconds(lambda: subprocess.run(['herdr-core', '--version'], env=env | {'PATH': os.environ['PATH']},
                                                                  stdout=subprocess.DEVNULL, check=True)))
        note('login shell', milliseconds(lambda: subprocess.run([SHELL, '-l', '-c', 'true'], env=env, check=True)))
        for way, extra in (('as an app', {}), ('as over ssh', OVER_SSH)):
            name = f'{os.path.basename(home)[-4:]}{turn}{len(extra)}'
            session, steps = started(home, name, **extra)
            for step, at in steps.items():
                note(f'{way}: {step}', (None, at))
            if extra:
                session.stop()
                continue
            if turn == 0:
                say('session with no Terminal', roles=footprints([session]))
            note('first Terminal', milliseconds(lambda: session.run(FILLED)))
            note('second Terminal', milliseconds(lambda: session.run(FILLED)))
            note('connect to a running server', milliseconds(lambda: connected(name, home, int)))
            note('socket of a running server', milliseconds(lambda: greeted(socket_of(home, name))))
            session.stop()
    for kind, times in seen.items():
        say('start', step=kind, ms=spread(times))


def drained(read):
    total, began = 0, time.monotonic()
    print('flooding', flush=True)
    ended = threading.Event()
    threading.Thread(target=lambda: (sys.stdin.read(), ended.set()), daemon=True).start()
    while not ended.is_set():
        total += read()
    print(round(total / (time.monotonic() - began) / 1e6, 1), flush=True)


def flood_in(name, home):
    session = Session(name, home)
    seen = [0]

    def count(body):
        seen[0] += len(body)

    session.outputs[session.run(FLOODS)] = count

    def read():
        before = seen[0]
        time.sleep(0.05)
        return seen[0] - before

    drained(read)
    session.close()


def flood_outside():
    pid, terminal = pty.fork()
    if pid == 0:
        os.execvp('yes', ['yes', 'roundup-flood'])
    drained(lambda: len(os.read(terminal, 65536)))
    os.kill(pid, 9)


def beside(flood, work):
    if flood is None:
        return work(), 0
    child = subprocess.Popen([sys.executable, __file__, 'flood', *flood], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    child.stdout.readline()
    time.sleep(0.5)
    result = work()
    return result, float(child.communicate()[0])


def type_keys(session, channel):
    echoed = threading.Event()
    session.outputs[channel] = lambda _: echoed.set()
    delays = []
    for key in range(KEYS):
        echoed.clear()
        pressed = time.perf_counter()
        session.send(channel, 0, bytes([97 + key % 26]))
        delays.append((time.perf_counter() - pressed) * 1000 if echoed.wait(ECHO_WAIT_S) else ECHO_WAIT_S * 1000)
        time.sleep(0.02)
    session.outputs.pop(channel)
    return delays


def filled(shape, count, terminals, home):
    sessions = [Session(f'{shape}{number:03}', home) for number in range(count)]
    typed = [sessions[number % count].run(FILLED) for number in range(terminals)]
    return sessions, typed[0]


def shapes(home, terminals, opened):
    made = {}
    for shape, count in (('all', 1), ('few', PLACES), ('own', terminals)):
        made[shape], took = milliseconds(lambda shape=shape, count=count: filled(shape, count, terminals, home))
        opened.extend(made[shape][0])
        time.sleep(2)
        roles = footprints(made[shape][0])
        say('memory', shape=shape, sessions=count, terminals=terminals, made_s=round(took / 1000, 2),
            mb=round(sum(role['mb'] for role in roles.values()), 1), roles=roles)
    typed = {f'{shape}: no flood': (*made[shape], None) for shape in ('all', 'own')}
    typed |= {
        'all: flood outside herdr-core': (*made['all'], ()),
        'all: flood in its session': (*made['all'], (made['all'][0][0].name, home)),
        'few: flood in its session': (*made['few'], (made['few'][0][0].name, home)),
        'few: flood in another session': (*made['few'], (made['few'][0][1].name, home)),
        'own: flood in another session': (*made['own'], (made['own'][0][1].name, home)),
    }
    delays, speeds = {name: [] for name in typed}, {name: [] for name in typed}
    for _ in range(ROUNDS):
        for name, (sessions, channel, flood) in typed.items():
            took, speed = beside(flood, lambda sessions=sessions, channel=channel: type_keys(sessions[0], channel))
            delays[name].append(took)
            speeds[name].append(speed)
            for session in {sessions[0], sessions[1 % len(sessions)]}:
                end_floods(session)
    for name, rounds in delays.items():
        say('echo', case=name, ms=spread([delay for one in rounds for delay in one]),
            p95_of_each_round=[spread(one)['p95'] for one in rounds], flood_mb_s=speeds[name], load=round(os.getloadavg()[0], 1))


def end_floods(session):
    for terminal in session.call('terminal.list')['terminals']:
        if FLOODS in terminal.get('argv', []):
            session.call('terminal.kill', terminal=terminal['address'])


def main():
    if sys.argv[1] == 'flood':
        return flood_in(*sys.argv[2:]) if sys.argv[2:] else flood_outside()
    home = tempfile.mkdtemp(prefix='cs-', dir='/tmp')
    opened = []
    try:
        start_steps(home)
        for terminals in map(int, sys.argv[1:]):
            shapes(home, terminals, opened)
    finally:
        for session in opened:
            session.stop()
        shutil.rmtree(home, ignore_errors=True)


if __name__ == '__main__':
    main()
