import json
import os
import tempfile
import unittest

from support import load

bench = load('bench_compare')


def keystroke(workload, p95s, dropped=0, **extra):
    return {'workload': workload, 'cpus': 16, 'loads': [1.0], 'exit': 0, 'reports': [{'p95': p, 'dropped': dropped} for p in p95s], **extra}


def passing():
    return [
        keystroke('idle', [9.0, 12.5, 11.0]),
        keystroke('flood', [14.0, 15.9, 13.0]),
        {'gpu_frame_p95_ms': 1.2, 'rss_10x_filled_mib': 80.0, 'resize_reflow_10k_ms': 3.1, 'threads_flat': True},
    ]


class Bench(unittest.TestCase):
    def verdict(self, documents):
        values, invalid = bench.collect(documents)
        return bench.judge(values, invalid)

    def test_gt10_every_run_under_16ms_with_zero_drops_passes(self):
        result = self.verdict(passing())
        self.assertEqual((result['verdict'], result['exit']), ('pass', 0))

    def test_gt10_one_run_at_exactly_16ms_fails_strictly(self):
        documents = passing()
        documents[0] = keystroke('idle', [9.0, 16.0, 9.0])
        result = self.verdict(documents)
        self.assertEqual(result['exit'], 1)
        self.assertEqual({r['gate'] for r in result['rows'] if r['status'] == 'fail'}, {'idle_keystroke_p95_ms'})

    def test_gt10_a_dropped_key_fails_even_with_fast_p95(self):
        documents = passing()
        documents[0] = keystroke('idle', [5.0], dropped=1)
        failing = [r['gate'] for r in self.verdict(documents)['rows'] if r['status'] == 'fail']
        self.assertEqual(failing, ['idle_keystroke_dropped'])

    def test_gt10_run_without_p95_or_under_load_is_invalid_never_a_pass(self):
        documents = passing()
        documents[0] = keystroke('idle', [5.0], loads=[40.0])
        self.assertEqual(self.verdict(documents)['verdict'], 'invalid')
        documents[0] = {'workload': 'idle', 'reports': [{'error': 'no key was echoed and rendered after the warm-up'}]}
        result = self.verdict(documents)
        self.assertEqual((result['verdict'], result['exit']), ('invalid', 2))

    def test_gt10_report_marked_exit_2_is_invalid(self):
        documents = passing()
        documents[0] = keystroke('idle', [5.0], exit=2, failures=['window covered'])
        self.assertEqual(self.verdict(documents)['verdict'], 'invalid')

    def test_gt11_gpu_frame_p95_of_2ms_fails_and_flood_missing_is_not_a_pass(self):
        documents = passing()
        documents[2]['gpu_frame_p95_ms'] = 2.0
        self.assertEqual(self.verdict(documents)['exit'], 1)
        result = self.verdict([passing()[0], passing()[2]])
        self.assertEqual(result['exit'], 1)
        self.assertIn('missing', {r['status'] for r in result['rows']})

    def test_gt12_rss_reflow_and_thread_gates_each_fail_on_their_miss(self):
        for key, bad in (('rss_10x_filled_mib', 100.0), ('resize_reflow_10k_ms', 5.0), ('threads_flat', False)):
            documents = passing()
            documents[2][key] = bad
            failing = [r['gate'] for r in self.verdict(documents)['rows'] if r['status'] == 'fail']
            self.assertEqual(failing, [key])

    def test_gt12_non_numeric_gate_value_is_invalid(self):
        documents = passing()
        documents[2]['rss_10x_filled_mib'] = 'lots'
        self.assertEqual(self.verdict(documents)['verdict'], 'invalid')

    def test_gt12_cli_strict_exit_baseline_and_markdown(self):
        with tempfile.TemporaryDirectory() as tmp:
            def write(name, data):
                path = os.path.join(tmp, name)
                json.dump(data, open(path, 'w'))
                return path
            baseline = write('xterm.json', {'rss_10x_filled_mib': 184.0})
            native = [arg for i, doc in enumerate(passing()) for arg in ('--native', write(f'n{i}.json', doc))]
            self.assertEqual(bench.main(['--baseline', baseline, *native, '--strict', '--markdown']), 0)
            bad = write('bad.json', {'gpu_frame_p95_ms': 9.0})
            self.assertEqual(bench.main(['--baseline', baseline, *native, '--native', bad, '--strict']), 1)
            self.assertEqual(bench.main(['--baseline', baseline, *native, '--native', bad]), 0)
            self.assertEqual(bench.main(['--baseline', baseline, '--native', os.path.join(tmp, 'absent.json'), '--strict']), 2)


if __name__ == '__main__':
    unittest.main()
