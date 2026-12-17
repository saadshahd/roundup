#!/usr/bin/env python3
"""L66: tests for loop/qa_issue.py."""
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'loop'))
spec = importlib.util.spec_from_file_location('qa_issue', ROOT / 'loop/qa_issue.py')
qa_issue = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qa_issue)
orders = qa_issue.orders

RUN_URL = 'https://github.com/saadshahd/roundup/actions/runs/999'


class FingerprintTests(unittest.TestCase):
    def test_l66_fingerprint_normalizes_ephemeral_ids_timestamps_ports_and_paths(self):
        a = (
            'l52-20261217T060000-101-1 at 2026-12-17T06:00:05Z on '
            'http://localhost:5199 (port 5199) in /tmp/wt-123/out/sweep-20261217T060000Z-101: '
            'todo at 1280×400: Drawer outside viewport'
        )
        b = (
            'l52-20261218T120000-999-2 at 2026-12-18T12:00:09Z on '
            'http://localhost:6200 (port 6200) in /home/runner/work/out/sweep-20261218T120000Z-999: '
            'todo at 1280×400: Drawer outside viewport'
        )
        c = (
            'l52-20261218T120000-999-2 at 2026-12-18T12:00:09Z on '
            'http://localhost:6200 (port 6200) in /home/runner/work/out/sweep-20261218T120000Z-999: '
            'todo at 1280×800: Drawer outside viewport'
        )
        self.assertEqual(qa_issue.fingerprint(a), qa_issue.fingerprint(b))
        self.assertNotEqual(qa_issue.fingerprint(a), qa_issue.fingerprint(c))


class LoadFindingsTests(unittest.TestCase):
    def test_l66_missing_or_incomplete_sweep_synthesizes_one_finding(self):
        with tempfile.TemporaryDirectory() as tmp:
            empty_dir = Path(tmp) / 'empty'
            empty_dir.mkdir()
            head, findings = qa_issue.load_findings(empty_dir)
            self.assertEqual(head, 'unknown')
            self.assertEqual(len(findings), 1)
            self.assertIn('no sweep record', findings[0]['text'])

            incomplete_dir = Path(tmp) / 'incomplete'
            incomplete_dir.mkdir()
            (incomplete_dir / 'sweep-1.json').write_text(
                json.dumps({'head': 'abc1234', 'complete': False, 'findings': []})
            )
            head, findings = qa_issue.load_findings(incomplete_dir)
            self.assertEqual(head, 'abc1234')
            self.assertEqual(len(findings), 1)
            self.assertIn('complete=false', findings[0]['text'])

            complete_empty_dir = Path(tmp) / 'complete_empty'
            complete_empty_dir.mkdir()
            (complete_empty_dir / 'sweep-1.json').write_text(
                json.dumps({'head': 'def5678', 'complete': True, 'findings': []})
            )
            head, findings = qa_issue.load_findings(complete_empty_dir)
            self.assertEqual(head, 'def5678')
            self.assertEqual(len(findings), 1)
            self.assertIn('no findings recorded', findings[0]['text'])


class ReportFindingsTests(unittest.TestCase):
    def _write_sweep(self, folder, findings, head='deadbeef', complete=True):
        record = {
            'head': head,
            'started': '2026-12-17T06:00:00Z',
            'complete': complete,
            'viewports': ['1280×400'],
            'scenarios': ['L52'],
            'findings': [{'id': f'f-{i}', 'text': text, 'at': '2026-12-17T06:00:01Z', 'scenario': None, 'test': None}
                         for i, text in enumerate(findings, 1)],
        }
        (Path(folder) / 'sweep-20261217T060000Z-1.json').write_text(json.dumps(record))

    def test_l66_deduplicates_bounds_to_three_and_dispatches_triage(self):
        with tempfile.TemporaryDirectory() as tmp:
            existing_fp = qa_issue.fingerprint('todo at 1280×400: closed Drawer remains on-screen')
            findings = [
                'todo at 1280×400: closed Drawer remains on-screen',  # matches marker
                'pad at 1280×400: Rail moved',  # matches title
                'workspace at 1280×400: Shelf hidden',
                'workspace at 1280×400: Shelf hidden',  # duplicate within same sweep
                'todo at 1280×800: Terminal visible',
                'pad at 1280×800: Drawer outside viewport',
                'pad at 1280×800: fourth unique finding should be capped',
            ]
            self._write_sweep(tmp, findings)

            open_issues = [
                {
                    'number': 101,
                    'state': 'open',
                    'title': 'qa: old title',
                    'body': f'<!-- qa-finding:{existing_fp} -->\nexisting',
                },
                {
                    'number': 102,
                    'state': 'open',
                    'title': 'qa: pad at 1280×400: Rail moved',
                    'body': 'tracked without marker',
                },
            ]

            calls = []
            created_counter = iter([201, 202, 203])

            def fake_call(*args):
                calls.append(args)
                if args[:2] == ('issue', 'create'):
                    num = next(created_counter)
                    return f'https://github.com/saadshahd/roundup/issues/{num}\n'
                if args[:3] == ('workflow', 'run', 'triage.yml'):
                    return ''
                raise AssertionError(f'unexpected call: {args}')

            with patch.object(orders, 'rest_issues', return_value=open_issues), \
                 patch.object(orders, 'call', side_effect=fake_call):
                created = qa_issue.report_findings(tmp, RUN_URL)

            self.assertEqual(created, [201, 202, 203])
            create_calls = [c for c in calls if c[:2] == ('issue', 'create')]
            triage_calls = [c for c in calls if c[:3] == ('workflow', 'run', 'triage.yml')]
            self.assertEqual(len(create_calls), 3)
            self.assertEqual(len(triage_calls), 3)

            first_create = create_calls[0]
            self.assertIn('--label', first_create)
            self.assertIn('bug', first_create)
            body = first_create[first_create.index('--body') + 1]
            expected_fp = qa_issue.fingerprint('workspace at 1280×400: Shelf hidden')
            self.assertIn(f'<!-- qa-finding:{expected_fp} -->', body)
            self.assertIn('deadbeef', body)
            self.assertIn(RUN_URL, body)
            self.assertIn('loop/qa-sweep.sh', body)

            self.assertEqual(
                [c[-1] for c in triage_calls],
                ['issue=201', 'issue=202', 'issue=203'],
            )

    def test_l66_api_error_fails_nonzero_before_creating_issues(self):
        with tempfile.TemporaryDirectory() as tmp:
            self._write_sweep(tmp, ['todo at 1280×400: Drawer outside viewport'])
            with patch.object(orders, 'rest_issues', side_effect=subprocess.CalledProcessError(1, ['gh'])), \
                 patch.object(orders, 'call') as mock_call:
                with self.assertRaises(subprocess.CalledProcessError):
                    qa_issue.report_findings(tmp, RUN_URL)
            mock_call.assert_not_called()

    def test_l66_cli_bad_args_exits_2(self):
        res = subprocess.run(['python3', str(ROOT / 'loop/qa_issue.py')], text=True, capture_output=True)
        self.assertEqual(res.returncode, 2)


if __name__ == '__main__':
    unittest.main()
