#!/usr/bin/env python3
"""L34: tests for loop/triage.py (Sonnet CI judge for bot-filed Issues)."""
import importlib.util
import json
import sys
import time
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / 'loop'))
spec = importlib.util.spec_from_file_location('triage', ROOT / 'loop/triage.py')
triage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(triage)
orders, builder = triage.orders, triage.builder

NOW = 1_791_000_000.0


def stamp(seconds_ago):
    return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(NOW - seconds_ago))


def bot_issue(number=10, login='claude[bot]', body='Real bug in editor.', labels=(), state='open'):
    return {
        'number': number,
        'title': 'Fix editor crash',
        'html_url': f'https://github.com/saadshahd/roundup/issues/{number}',
        'state': state,
        'body': body,
        'labels': [{'name': name} for name in labels],
        'user': {'login': login},
    }


class TriageTaskTests(unittest.TestCase):
    def test_l34_non_bot_or_already_triaged_or_approved_skips(self):
        cases = [
            ('owner issue', bot_issue(login='saadshahd'), [], {}),
            ('closed issue', bot_issue(state='closed'), [], {}),
            ('already triaged', bot_issue(), [{'user': {'login': 'github-actions[bot]'}, 'body': '<!-- triage:approve -->\nok', 'created_at': stamp(60)}], {}),
            ('owner thumbs-up', bot_issue(), [], {10: [{'user': {'login': 'saadshahd'}}]}),
            ('triage bot thumbs-up', bot_issue(), [], {10: [{'user': {'login': 'github-actions[bot]'}}]}),
        ]
        for name, item, comments, reactions in cases:
            with self.subTest(name=name):
                def fake_gh(*args, **_kwargs):
                    if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10/comments'):
                        return [comments]
                    if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10'):
                        return item
                    if args[0] == 'api' and args[1] == 'graphql':
                        return {'data': {'repository': {'i10': {'reactions': {'nodes': reactions.get(10, [])}}}}}
                    raise AssertionError(f'unexpected gh call: {args}')

                with patch.object(orders, 'gh', side_effect=fake_gh):
                    mode, payload = triage.triage_task(10, now=NOW)
                self.assertEqual((mode, payload), ('skip', None))

    def test_l34_frozen_issue_fast_paths_to_user_without_model(self):
        frozen_body = 'Key: L99\nSpecification: [scenarios/loop-rules.md](https://github.com/saadshahd/roundup/blob/main/scenarios/loop-rules.md)\n'
        item = bot_issue(body=frozen_body)

        def fake_gh(*args, **_kwargs):
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10/comments'):
                return [[]]
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10'):
                return item
            if args[0] == 'api' and args[1] == 'graphql':
                return {'data': {'repository': {'i10': {'reactions': {'nodes': []}}}}}
            raise AssertionError(f'unexpected gh call: {args}')

        with patch.object(orders, 'gh', side_effect=fake_gh):
            mode, payload = triage.triage_task(10, now=NOW)
        self.assertEqual(mode, 'fast')
        self.assertEqual(payload['verdict'], 'user')
        self.assertIn('L118', payload['reason'])

    def test_l34_hourly_cap_fast_paths_to_user_without_model(self):
        item = bot_issue()
        recent = [{'user': {'login': 'github-actions[bot]'}, 'body': '<!-- triage:approve -->\nok', 'created_at': stamp(60 * i)}
                  for i in range(1, 11)]

        def fake_gh(*args, **_kwargs):
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10/comments'):
                return [[]]
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10'):
                return item
            if args[0] == 'api' and args[1] == 'graphql':
                return {'data': {'repository': {'i10': {'reactions': {'nodes': []}}}}}
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/comments'):
                return [recent]
            raise AssertionError(f'unexpected gh call: {args}')

        with patch.object(orders, 'gh', side_effect=fake_gh):
            mode, payload = triage.triage_task(10, now=NOW)
        self.assertEqual(mode, 'fast')
        self.assertEqual(payload['verdict'], 'user')
        self.assertIn('10/hr', payload['reason'])

    def test_l34_eligible_issue_prepares_run_task_with_open_titles(self):
        item = bot_issue()

        def fake_gh(*args, **_kwargs):
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10/comments'):
                return [[]]
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10'):
                return item
            if args[0] == 'api' and args[1] == 'graphql':
                return {'data': {'repository': {'i10': {'reactions': {'nodes': []}}}}}
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/comments'):
                return [[]]
            if args[:2] == ('issue', 'list'):
                return [{'number': 10, 'title': 'Fix editor crash', 'labels': []},
                        {'number': 42, 'title': 'Existing open issue', 'labels': [{'name': 'bug'}]}]
            raise AssertionError(f'unexpected gh call: {args}')

        with patch.object(orders, 'gh', side_effect=fake_gh):
            mode, payload = triage.triage_task(10, now=NOW)
        self.assertEqual(mode, 'run')
        self.assertIn('Fix editor crash', payload)
        self.assertIn('#42: Existing open issue [bug]', payload)
        self.assertNotIn('#10: Fix editor crash', payload)


class TriagePostTests(unittest.TestCase):
    def run_post(self, answer, ran=True, item=None):
        item = item or bot_issue()
        writes = []

        def fake_gh(*args, **_kwargs):
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10/comments'):
                return [[]]
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues/10'):
                return item
            raise AssertionError(f'unexpected gh call: {args}')

        with patch.object(orders, 'gh', side_effect=fake_gh), \
             patch.object(orders, 'call', side_effect=lambda *a: writes.append(a) or ''), \
             patch.object(builder, 'call', side_effect=lambda *a: writes.append(a) or ''):
            triage.triage_post(10, answer, ran)
        return writes

    def test_l34_approve_posts_comment_reaction_and_dispatches_build(self):
        writes = self.run_post(json.dumps({'verdict': 'approve', 'reason': 'Valid regression aligned with P3.'}))
        self.assertEqual(writes, [
            ('api', 'repos/{owner}/{repo}/issues/10/comments', '-f', 'body=<!-- triage:approve -->\nValid regression aligned with P3.'),
            ('api', 'repos/{owner}/{repo}/issues/10/reactions', '-f', 'content=+1'),
            ('workflow', 'run', 'build.yml', '--ref', 'main'),
        ])

    def test_l34_reject_posts_comment_and_closes_not_planned(self):
        writes = self.run_post(json.dumps({'verdict': 'reject', 'reason': 'Duplicate issue.', 'duplicate_of': 42}))
        self.assertEqual(writes, [
            ('issue', 'close', '10', '--reason', 'not planned', '--comment', '<!-- triage:reject -->\nDuplicate issue. (Duplicate of #42.)'),
        ])

    def test_l34_user_posts_comment_and_adds_needs_user_label(self):
        writes = self.run_post(json.dumps({'verdict': 'user', 'reason': 'Requires owner product choice.'}))
        self.assertEqual(writes, [
            ('api', 'repos/{owner}/{repo}/issues/10/labels', '-f', 'labels[]=flag:needs-user'),
            ('api', 'repos/{owner}/{repo}/issues/10/comments', '-f', 'body=<!-- triage:user -->\nRequires owner product choice.'),
        ])

    def test_l34_invalid_or_missing_verdict_fails_closed_to_user(self):
        for bad, ran in (('', False), ('not json', True), ('{"verdict":"unknown","reason":"x"}', True), ('{"verdict":"approve","reason":""}', True)):
            with self.subTest(bad=bad, ran=ran):
                writes = self.run_post(bad, ran=ran)
                self.assertEqual(writes[0], ('api', 'repos/{owner}/{repo}/issues/10/labels', '-f', 'labels[]=flag:needs-user'))
                self.assertTrue(writes[1][3].startswith('body=<!-- triage:user -->\n'))

    def test_l34_post_refuses_to_approve_frozen_issue(self):
        frozen = bot_issue(body='Specification: [scenarios/loop-rules.md](https://github.com/saadshahd/roundup/blob/main/scenarios/loop-rules.md)')
        writes = self.run_post(json.dumps({'verdict': 'approve', 'reason': 'Looks good.'}), item=frozen)
        self.assertEqual(writes[0], ('api', 'repos/{owner}/{repo}/issues/10/labels', '-f', 'labels[]=flag:needs-user'))
        self.assertIn('L118', writes[1][3])


class TriageNextTests(unittest.TestCase):
    def run_next(self, items, reactions=None, comments=None):
        reactions = reactions or {}
        comments = comments or {}

        def fake_gh(*args, **_kwargs):
            if args[0] == 'api' and args[1].startswith('repos/{owner}/{repo}/issues?state=open'):
                return [items]
            if args[0] == 'api' and args[1] == 'graphql':
                return {'data': {'repository': {
                    f'i{item["number"]}': {'reactions': {'nodes': reactions.get(item['number'], [])}}
                    for item in items if item['state'] == 'open' and item['user']['login'] in orders.APPS
                }}}
            for item in items:
                n = item['number']
                if args[0] == 'api' and args[1].startswith(f'repos/{{owner}}/{{repo}}/issues/{n}/comments'):
                    return [comments.get(n, [])]
            raise AssertionError(f'unexpected gh call: {args}')

        with patch.object(orders, 'gh', side_effect=fake_gh):
            return triage.next_issue()

    def test_l34_next_picks_oldest_eligible_bot_issue_and_skips_ineligible(self):
        items = [
            bot_issue(number=1, login='saadshahd'),
            bot_issue(number=2, login='claude[bot]', labels=('flag:needs-user',)),
            bot_issue(number=3, login='github-actions[bot]', labels=('flag:needs-mac',)),
            bot_issue(number=4, login='claude[bot]'),
            bot_issue(number=5, login='github-actions[bot]'),
            bot_issue(number=7, login='github-actions[bot]'),
            bot_issue(number=6, login='claude[bot]'),
        ]
        reactions = {4: [{'user': {'login': 'saadshahd'}}]}
        comments = {
            5: [{'user': {'login': 'github-actions[bot]'}, 'body': '<!-- triage:approve -->\nok', 'created_at': stamp(60)}],
        }
        self.assertEqual(self.run_next(items, reactions=reactions, comments=comments), 6)

    def test_l34_next_exits_3_when_no_eligible_issue(self):
        items = [
            bot_issue(number=1, login='saadshahd'),
            bot_issue(number=2, login='claude[bot]', labels=('flag:needs-user',)),
        ]
        self.assertIsNone(self.run_next(items))
        with patch.object(triage, 'next_issue', return_value=None):
            self.assertEqual(triage.main(['next']), 3)
            self.assertEqual(triage.main(['task', '', '/tmp/unused-answer.txt']), 3)


if __name__ == '__main__':
    unittest.main()
