#!/usr/bin/env python3
import argparse
import json
import sys

KEYSTROKE_LIMIT_MS = 16.0
GATES = {
    'idle_keystroke_p95_ms': {'limit': KEYSTROKE_LIMIT_MS, 'unit': 'ms', 'scenario': 'GT10'},
    'idle_keystroke_dropped': {'limit': 0, 'unit': 'keys', 'scenario': 'GT10'},
    'flood_keystroke_p95_ms': {'limit': KEYSTROKE_LIMIT_MS, 'unit': 'ms', 'scenario': 'GT11'},
    'flood_keystroke_dropped': {'limit': 0, 'unit': 'keys', 'scenario': 'GT11'},
    'gpu_frame_p95_ms': {'limit': 2.0, 'unit': 'ms', 'scenario': 'GT11'},
    'rss_10x_filled_mib': {'limit': 100.0, 'unit': 'MiB', 'scenario': 'GT12'},
    'resize_reflow_10k_ms': {'limit': 5.0, 'unit': 'ms', 'scenario': 'GT12'},
}
XTERM_RSS_BASELINE_MIB = 184.0
FLAT_THREADS = 'threads_flat'


def number(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or value != value or value in (float('inf'), float('-inf')):
        return None
    return float(value)


def keystroke_gates(workload, document):
    runs = document.get('reports')
    if not isinstance(runs, list) or not runs:
        return {}, [f'{workload} keystroke report has no runs']
    invalid = []
    p95s, drops = [], []
    if document.get('exit') == 2 or document.get('verdict') == 'invalid':
        invalid.append(f'{workload} keystroke report is marked invalid (exit 2): {document.get("failures", document.get("error", "no reason given"))}')
    for index, run in enumerate(runs, 1):
        p95, dropped = number(run.get('p95')), number(run.get('dropped'))
        if p95 is None or dropped is None:
            invalid.append(f'{workload} run {index}: {run.get("error", "no p95 or dropped count")}')
            continue
        p95s.append(p95)
        drops.append(dropped)
    cpus = number(document.get('cpus'))
    for load in document.get('loads') or []:
        if number(load) is not None and cpus and load / cpus > 1.0:
            invalid.append(f'{workload} run under load {load} on {int(cpus)} CPUs')
            break
    values = {}
    if p95s:
        values[f'{workload}_keystroke_p95_ms'] = max(p95s)
        values[f'{workload}_keystroke_dropped'] = sum(drops)
    return values, invalid


def collect(documents):
    values, invalid = {}, []
    for document in documents:
        workload = document.get('workload')
        if 'reports' in document:
            if workload not in ('idle', 'flood'):
                invalid.append('keystroke report names no workload (idle or flood)')
            else:
                got, bad = keystroke_gates(workload, document)
                values.update(got)
                invalid.extend(bad)
        for key in GATES:
            if key in document:
                value = number(document[key])
                if value is None:
                    invalid.append(f'{key} is not a finite number')
                else:
                    values[key] = value
        if FLAT_THREADS in document:
            values[FLAT_THREADS] = document[FLAT_THREADS]
    return values, invalid


def judge(values, invalid):
    rows = []
    for key, gate in GATES.items():
        value = values.get(key)
        if value is None:
            status = 'missing'
        else:
            status = 'pass' if value < gate['limit'] or (gate['limit'] == 0 and value == 0) else 'fail'
        rows.append({'gate': key, 'scenario': gate['scenario'], 'value': value, 'limit': gate['limit'], 'unit': gate['unit'], 'status': status})
    flat = values.get(FLAT_THREADS)
    rows.append({'gate': FLAT_THREADS, 'scenario': 'GT12', 'value': flat, 'limit': True, 'unit': '', 'status': 'missing' if flat is None else 'pass' if flat is True else 'fail'})
    if invalid:
        verdict, exit_code = 'invalid', 2
    elif any(row['status'] != 'pass' for row in rows):
        verdict, exit_code = 'fail', 1
    else:
        verdict, exit_code = 'pass', 0
    return {'verdict': verdict, 'exit': exit_code, 'invalid': invalid, 'rows': rows}


def baseline_rss(document):
    value = number(document.get('rss_10x_filled_mib'))
    return value if value is not None else XTERM_RSS_BASELINE_MIB


def table(result, baseline):
    lines = ['| gate | scenario | value | limit | status |', '| --- | --- | --- | --- | --- |']
    for row in result['rows']:
        value = 'n/a' if row['value'] is None else row['value']
        limit = 'true' if row['limit'] is True else f'< {row["limit"]} {row["unit"]}'
        lines.append(f'| {row["gate"]} | {row["scenario"]} | {value} {row["unit"]} | {limit} | {row["status"]} |')
    lines.append('')
    lines.append(f'xterm baseline rss_10x_filled_mib: {baseline} MiB')
    for reason in result['invalid']:
        lines.append(f'invalid: {reason}')
    lines.append(f'verdict: {result["verdict"]}')
    return '\n'.join(lines)


def read(path):
    with open(path, encoding='utf-8') as handle:
        return json.load(handle)


def main(argv=None):
    parser = argparse.ArgumentParser(description='Judge native GPU Terminal benchmark reports against the GT10 to GT12 gates')
    parser.add_argument('--baseline', required=True)
    parser.add_argument('--native', action='append', required=True)
    parser.add_argument('--strict', action='store_true')
    parser.add_argument('--markdown', action='store_true')
    args = parser.parse_args(argv)
    try:
        baseline = baseline_rss(read(args.baseline))
        values, invalid = collect([read(path) for path in args.native])
    except (OSError, ValueError, AttributeError) as error:
        print(f'bench_compare: {error}', file=sys.stderr)
        return 2
    result = judge(values, invalid)
    result['xterm_rss_10x_filled_mib'] = baseline
    print(table(result, baseline) if args.markdown else json.dumps(result))
    for row in result['rows']:
        if row['status'] != 'pass':
            print(f'{row["scenario"]} {row["gate"]}: {row["status"]} ({row["value"]} {row["unit"]}, limit < {row["limit"]})', file=sys.stderr)
    return result['exit'] if args.strict else (2 if result['verdict'] == 'invalid' else 0)


if __name__ == '__main__':
    sys.exit(main())
