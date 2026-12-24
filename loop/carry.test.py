#!/usr/bin/env python3
import importlib.util
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location('builder', ROOT / 'loop/builder.py')
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)
carry = builder.carry

HEAD, JUDGED_HEAD = 'a' * 40, 'b' * 40
HEAD2, HEAD3 = 'c' * 40, 'd' * 40
BOT_LOGIN, BOT_EMAIL = builder.engines.CLAUDE_ACCOUNT
# Recorded GitHub diffs (L103). JUDGED is copy.ts of #7910's head 1955d6b8e8, the diff at the head the critic last judged.
# #7907's third head (5a47d06cae) changed only the Rust test inside `mod tests` of resume.rs; #7910's second head (e332328aa1)
# changed restart.rs and two test files. Test hunks are cut after their first lines: the filter reads no further.
JUDGED = r'''diff --git a/apps/desktop/src/app/copy.ts b/apps/desktop/src/app/copy.ts
index e74afd6b70..9701604e6e 100644
--- a/apps/desktop/src/app/copy.ts
+++ b/apps/desktop/src/app/copy.ts
@@ -51,5 +51,5 @@ export const copy = {
   coreFailure_core_protocol: "Terminals answered in a way the App cannot read.",
   coreFailure_core_io: "Terminals could not be reached.",
   coreFailure_named: (label: string, agent: string, address: string) =>
-    address === "none" ? `${label} Agent ${agent}.` : `${label} Agent ${agent} was on Terminal ${address}.`,
+    address === "none" ? `${label} Agent ${agent} was affected.` : `${label} Agent ${agent} was on Terminal ${address}.`,
 } as const;
'''
INLINE_TEST_7907 = r'''diff --git a/crates/agents/src/resume.rs b/crates/agents/src/resume.rs
index 2b047a772e..90f7c78319 100644
--- a/crates/agents/src/resume.rs
+++ b/crates/agents/src/resume.rs
@@ -735,11 +735,53 @@ mod tests {
     use super::*;
     use crate::tests::*;
 
-    #[test]
-    fn u7191d_resume_cleanup_frees_after_a_failure() {
-        let lost = RpcError::internal("core_closed: the core closed");
-        assert!(core_lost(&lost));
-        assert!(!core_lost(&RpcError::internal("core_silent: no answer")));
+    #[tokio::test]
+    async fn u7191d_resume_cleanup_frees_after_a_failure() {
+        for (failure, freed) in [
'''
TEST_FILES_7910 = r'''diff --git a/crates/messages/src/tests/a35_tests/retirement.rs b/crates/messages/src/tests/a35_tests/retirement.rs
index ea7538460c..f8cf7147ee 100644
--- a/crates/messages/src/tests/a35_tests/retirement.rs
+++ b/crates/messages/src/tests/a35_tests/retirement.rs
@@ -304,25 +304,3 @@ async fn u7191d_the_retirement_hold_frees_after_a_failure() {
     h.messages.take_over_restart("door", "r").await.unwrap();
     h.messages.reserve_restart("door", "r", None).await.unwrap();
 }
-
-#[tokio::test]
-async fn u7191d_a_start_failure_that_typed_nothing_frees_the_hold() {
-    let dir = tempfile::tempdir().unwrap();
diff --git a/crates/rupd/tests/support/mode_prompt.rs b/crates/rupd/tests/support/mode_prompt.rs
index 45435b8709..4ee4ee3e55 100644
--- a/crates/rupd/tests/support/mode_prompt.rs
+++ b/crates/rupd/tests/support/mode_prompt.rs
@@ -754,7 +754,7 @@ fn project_db(run: &Run) -> std::path::PathBuf {
         .expect("the Project database")
 }
 
-/// Fail one Restart on the missing program, leaving its hold `Reserved` under `key`.
+/// Fail one Restart on the missing program.
 async fn fail_start(run: &mut Run, key: &str) {
     let fake = run.dir.path().join("claude");
'''
SOURCE_7910 = r'''diff --git a/crates/rupd/src/restart.rs b/crates/rupd/src/restart.rs
index c062e658b0..baf711654c 100644
--- a/crates/rupd/src/restart.rs
+++ b/crates/rupd/src/restart.rs
@@ -88,9 +88,9 @@ impl Daemon {
                 Ok(fresh) => fresh,
                 Err(error) => {
                     // The lifecycle result confirms cleanup; an interrupted/unknown launch
-                    // keeps Starting. Retain the reservation and its original prompt bytes.
+                    // keeps Starting. Any other failure typed nothing, so the hold frees at once.
                     if error.code != code::UNKNOWN_OUTCOME {
-                        messages.set_session_restart(&p.id, &key, SessionRestart::Reserved)?;
+                        messages.free_restart(&p.id, &key).await?;
                     }
                     return Err(self.named_failure(node, None, error));
                 }
'''
MIXED_7907 = r'''diff --git a/crates/agents/src/resume.rs b/crates/agents/src/resume.rs
--- a/crates/agents/src/resume.rs
+++ b/crates/agents/src/resume.rs
@@ -10,2 +10,3 @@ mod tests {
     }
+fn production() {}
 }
'''


class Heads:
    """The PR's diffs by head, its comments (oldest first), commit/Actions metadata, and the statuses builder.py writes."""

    def __init__(self, notes, diffs, commits=None, runs=None, jobs=None):
        self.notes, self.diffs, self.commits = notes, diffs, commits or {}
        self.runs, self.jobs, self.writes = runs or {}, jobs or {}, []

    def compare(self, *args):
        diff = self.diffs[args[1].rsplit('...', 1)[1]]
        if isinstance(diff, Exception):
            raise diff
        return diff

    def gh(self, *args):
        path = args[1]
        if '/compare/' in path:
            raise subprocess.CalledProcessError(1, 'gh')
        if '/commits/' in path:
            sha = path.rsplit('/commits/', 1)[1]
            value = self.commits.get(sha)
            if isinstance(value, Exception):
                raise value
            if value is None:
                raise subprocess.CalledProcessError(1, 'gh')
            return value
        if '/actions/runs/' in path and '/jobs' in path:
            run_id = path.split('/actions/runs/', 1)[1].split('/jobs', 1)[0]
            value = self.jobs.get(run_id)
            if isinstance(value, Exception):
                raise value
            return dict(jobs=value or [])
        if '/actions/runs/' in path:
            run_id = path.rsplit('/actions/runs/', 1)[1]
            value = self.runs.get(run_id)
            if isinstance(value, Exception):
                raise value
            if value is None:
                raise subprocess.CalledProcessError(1, 'gh')
            return value
        raise AssertionError(f'unexpected gh call: {args}')

    def __enter__(self):
        self.patches = [patch.object(carry.orders, 'marked', return_value=self.notes),
                        patch.object(carry.orders, 'call', side_effect=self.compare),
                        patch.object(carry.orders, 'gh', side_effect=self.gh),
                        patch.object(builder, 'call', side_effect=lambda *args: self.writes.append(args))]
        for p in self.patches:
            p.start()
        return self

    def __exit__(self, *_):
        for p in self.patches:
            p.stop()


def critic(verdict, head=JUDGED_HEAD, created='2026-11-25T10:00:00Z'):
    return dict(body=f'CRITIC: {verdict}\nHead: {head}\n\nthe finding', created_at=created)


def verdict(marker, answer, head=JUDGED_HEAD, created='2026-11-25T10:00:00Z'):
    return dict(body=f'{marker} {answer}\nHead: {head}\n\nok', created_at=created)


def lint_fix_commit(parent=JUDGED_HEAD, run_id='50405071867', files=None, author_login=BOT_LOGIN, committer_login=BOT_LOGIN,
                    author_email=BOT_EMAIL, committer_email=BOT_EMAIL, message=None, parents=None):
    return dict(
        parents=[dict(sha=parent)] if parents is None else [dict(sha=p) for p in parents],
        author=dict(login=author_login) if author_login is not None else None,
        committer=dict(login=committer_login) if committer_login is not None else None,
        commit=dict(
            author=dict(email=author_email),
            committer=dict(email=committer_email),
            message=f'{carry.LINT_FIX_SUBJECT}\n\nAuthor-Agent: lint-fix-{run_id}' if message is None else message,
        ),
        files=[dict(filename='apps/desktop/src/app/copy.ts', status='modified')] if files is None else files,
    )


VALID_RUN = {'50405071867': dict(path='.github/workflows/fix.yml', event='workflow_run')}
VALID_JOBS = {'50405071867': [
    dict(name='lint-fix', status='completed', conclusion='success'),
    dict(name='lint-push', status='in_progress', conclusion=None),
    dict(name='fix-run', status='queued', conclusion=None),
]}
COMPLETED_JOBS = {'50405071867': [
    dict(name='lint-fix', status='completed', conclusion='success'),
    dict(name='lint-push', status='completed', conclusion='success'),
    dict(name='fix-run', status='completed', conclusion='skipped'),
]}
FORMATTED = JUDGED.replace('    address', '  address')
LINT_FIXED = JUDGED.replace('was affected.', 'was affected!')


class Carry(unittest.TestCase):
    def test_l103_a_head_that_changes_only_tests_carries_the_last_verdict_with_no_model(self):
        for name, verdict, tests in (('#7907 third head', 'reject', INLINE_TEST_7907), ('#7910 second head less restart.rs', 'reject', TEST_FILES_7910),
                                     ('an approve', 'approve', INLINE_TEST_7907)):
            with self.subTest(name), Heads([critic(verdict)], {HEAD: JUDGED + tests, JUDGED_HEAD: JUDGED}) as heads:
                self.assertTrue(builder.carried_over_tests(dict(number=9, headRefOid=HEAD), 'https://run/7'))
                self.assertEqual(heads.writes, [('api', f'repos/{{owner}}/{{repo}}/statuses/{HEAD}',
                                                 '-f', f'state={"success" if verdict == "approve" else "failure"}', '-f', 'context=critic',
                                                 '-f', f'description=Only tests changed since {JUDGED_HEAD[:9]}, which the critic run answered {verdict}',
                                                 '-f', 'target_url=https://run/7')])

    def test_l103_a_head_that_changes_source_or_is_judged_again_runs_the_critic(self):
        for name, now in (('#7910 second head', JUDGED + TEST_FILES_7910 + SOURCE_7910), ('a mod tests hunk that reaches production', JUDGED + MIXED_7907),
                          ('GitHub cannot diff the head', subprocess.CalledProcessError(1, 'gh')), ('a rerun on the judged head', None)):
            head = JUDGED_HEAD if now is None else HEAD
            with self.subTest(name), Heads([critic('reject')], {HEAD: now, JUDGED_HEAD: JUDGED}) as heads:
                self.assertFalse(builder.carried_over_tests(dict(number=9, headRefOid=head), 'https://run/7'))
                self.assertEqual(heads.writes, [])

    def test_l103_a_carried_reject_reaches_its_fix_run_unless_the_source_changed(self):
        for now, wanted in ((JUDGED + INLINE_TEST_7907, True), (JUDGED + SOURCE_7910, False)):
            with Heads([], {HEAD: now, JUDGED_HEAD: JUDGED}):
                self.assertEqual(carry.open_reject(HEAD, [critic('reject')], 0), wanted)
        self.assertFalse(carry.open_reject(HEAD, [critic('approve')], 0))
        self.assertFalse(carry.open_reject(JUDGED_HEAD, [critic('reject')], carry.orders.created('2026-11-25T11:00:00Z')), 'a fix run began after it')

    def test_l24_formatting_only_fix_carries_approval_by_patch_id(self):
        for marker, context in (('VERDICT:', 'review'), ('CRITIC:', 'critic')):
            with self.subTest(context), Heads([verdict(marker, 'approve')], {HEAD: FORMATTED, JUDGED_HEAD: JUDGED}) as heads:
                self.assertTrue(builder.carried(dict(number=9, headRefOid=HEAD), marker, context))
                self.assertEqual(heads.writes, [('api', f'repos/{{owner}}/{{repo}}/statuses/{HEAD}',
                                                 '-f', 'state=success', '-f', f'context={context}',
                                                 '-f', f'description=The diff is unchanged since {JUDGED_HEAD[:9]}, which the {context} run approved',
                                                 '-f', 'target_url=')])

    def test_l24_l103_verified_lint_fix_carries_review_and_critic_approval(self):
        for name, jobs in (('in-progress lint-push', VALID_JOBS), ('completed lint-push', COMPLETED_JOBS)):
            for marker, context in (('VERDICT:', 'review'), ('CRITIC:', 'critic')):
                with self.subTest(f'{name}:{context}'), Heads(
                    [verdict(marker, 'approve')],
                    {HEAD: LINT_FIXED, JUDGED_HEAD: JUDGED},
                    commits={HEAD: lint_fix_commit(parent=JUDGED_HEAD)},
                    runs=VALID_RUN,
                    jobs=jobs,
                ) as heads:
                    self.assertTrue(builder.carried(dict(number=9, headRefOid=HEAD), marker, context))
                    self.assertEqual(heads.writes, [('api', f'repos/{{owner}}/{{repo}}/statuses/{HEAD}',
                                                     '-f', 'state=success', '-f', f'context={context}',
                                                     '-f', f'description=Only verified lint fixes changed since {JUDGED_HEAD[:9]}, which the {context} run approved',
                                                     '-f', 'target_url=')])
                    self.assertTrue(carry.stands_for(HEAD, JUDGED_HEAD, marker, allow_lint_fix=True))

    def test_l24_chained_lint_fix_and_patch_id_base_carry_approval(self):
        commits = {
            HEAD2: lint_fix_commit(parent=HEAD),
            HEAD: lint_fix_commit(parent=HEAD3),
            HEAD3: dict(parents=[dict(sha=JUDGED_HEAD), dict(sha='9' * 40)], author=dict(login=BOT_LOGIN),
                        committer=dict(login=BOT_LOGIN), commit=dict(author=dict(email=BOT_EMAIL), committer=dict(email=BOT_EMAIL), message='Merge main'),
                        files=[]),
        }
        with Heads([verdict('VERDICT:', 'approve', head=JUDGED_HEAD)],
                   {HEAD2: LINT_FIXED, HEAD3: FORMATTED, JUDGED_HEAD: JUDGED},
                   commits=commits, runs=VALID_RUN, jobs=COMPLETED_JOBS):
            self.assertEqual(carry.carried_approval(dict(number=9, headRefOid=HEAD2), 'VERDICT:'), (JUDGED_HEAD, True))

    def test_l24_spoofed_lint_fix_commits_never_carry_approval(self):
        bad_cases = [
            ('non-bot author', lint_fix_commit(author_login='saadshahd', committer_login='saadshahd'), VALID_RUN, COMPLETED_JOBS),
            ('wrong email', lint_fix_commit(author_email='evil@example.com'), VALID_RUN, COMPLETED_JOBS),
            ('builder trailer', lint_fix_commit(message=f'{carry.LINT_FIX_SUBJECT}\n\nAuthor-Agent: builder-50405071867'), VALID_RUN, COMPLETED_JOBS),
            ('extra message line', lint_fix_commit(message=f'{carry.LINT_FIX_SUBJECT}\n\nSneaky edit\n\nAuthor-Agent: lint-fix-50405071867'), VALID_RUN, COMPLETED_JOBS),
            ('non-FIXED file', lint_fix_commit(files=[dict(filename='package.json', status='modified')]), VALID_RUN, COMPLETED_JOBS),
            ('mixed non-FIXED file', lint_fix_commit(files=[dict(filename='a.ts', status='modified'), dict(filename='.github/workflows/check.yml', status='modified')]), VALID_RUN, COMPLETED_JOBS),
            ('deleted file', lint_fix_commit(files=[dict(filename='a.ts', status='removed')]), VALID_RUN, COMPLETED_JOBS),
            ('added file', lint_fix_commit(files=[dict(filename='a.ts', status='added')]), VALID_RUN, COMPLETED_JOBS),
            ('empty file list', lint_fix_commit(files=[]), VALID_RUN, COMPLETED_JOBS),
            ('truncated 300 files', lint_fix_commit(files=[dict(filename=f'f{i}.ts', status='modified') for i in range(300)]), VALID_RUN, COMPLETED_JOBS),
            ('merge commit', lint_fix_commit(parents=[JUDGED_HEAD, '9' * 40]), VALID_RUN, COMPLETED_JOBS),
            ('missing actions run', lint_fix_commit(), {}, COMPLETED_JOBS),
            ('wrong workflow path', lint_fix_commit(), {'50405071867': dict(path='.github/workflows/build.yml', event='workflow_run')}, COMPLETED_JOBS),
            ('wrong workflow event', lint_fix_commit(), {'50405071867': dict(path='.github/workflows/fix.yml', event='workflow_dispatch')}, COMPLETED_JOBS),
            ('model fix-run ran', lint_fix_commit(), VALID_RUN, {'50405071867': [
                dict(name='lint-fix', status='completed', conclusion='success'),
                dict(name='lint-push', status='completed', conclusion='success'),
                dict(name='fix-run', status='in_progress', conclusion=None),
            ]}),
            ('lint-fix job failed', lint_fix_commit(), VALID_RUN, {'50405071867': [
                dict(name='lint-fix', status='completed', conclusion='failure'),
                dict(name='lint-push', status='completed', conclusion='skipped'),
            ]}),
        ]
        for name, commit_obj, runs, jobs in bad_cases:
            with self.subTest(name), Heads([verdict('VERDICT:', 'approve')], {HEAD: LINT_FIXED, JUDGED_HEAD: JUDGED},
                                           commits={HEAD: commit_obj}, runs=runs, jobs=jobs) as heads:
                self.assertFalse(builder.carried(dict(number=9, headRefOid=HEAD), 'VERDICT:', 'review'))
                self.assertEqual(heads.writes, [])

    def test_l24_model_fix_commit_never_carries_even_with_lint_fix_on_top(self):
        model_commit = dict(
            parents=[dict(sha=JUDGED_HEAD)],
            author=dict(login=BOT_LOGIN),
            committer=dict(login=BOT_LOGIN),
            commit=dict(author=dict(email=BOT_EMAIL), committer=dict(email=BOT_EMAIL),
                        message='Fix clippy warning\n\nAuthor-Agent: builder-999'),
            files=[dict(filename='crates/rupd/src/restart.rs', status='modified')],
        )
        with Heads([verdict('VERDICT:', 'approve')],
                   {HEAD: JUDGED + SOURCE_7910, HEAD2: LINT_FIXED + SOURCE_7910, JUDGED_HEAD: JUDGED},
                   commits={HEAD: model_commit, HEAD2: lint_fix_commit(parent=HEAD)},
                   runs=VALID_RUN, jobs=COMPLETED_JOBS) as heads:
            self.assertFalse(builder.carried(dict(number=9, headRefOid=HEAD), 'VERDICT:', 'review'))
            self.assertFalse(builder.carried(dict(number=9, headRefOid=HEAD2), 'VERDICT:', 'review'))
            self.assertEqual(heads.writes, [])

    def test_l24_newer_reject_blocks_carrying_older_approval_across_lint_fix(self):
        notes = [verdict('VERDICT:', 'approve', head=JUDGED_HEAD, created='2026-11-25T09:00:00Z'),
                 verdict('VERDICT:', 'reject', head=JUDGED_HEAD, created='2026-11-25T10:00:00Z')]
        with Heads(notes, {HEAD: LINT_FIXED, JUDGED_HEAD: JUDGED},
                   commits={HEAD: lint_fix_commit(parent=JUDGED_HEAD)}, runs=VALID_RUN, jobs=COMPLETED_JOBS) as heads:
            self.assertFalse(builder.carried(dict(number=9, headRefOid=HEAD), 'VERDICT:', 'review'))
            self.assertEqual(heads.writes, [])

    def test_l24_a_change_to_tests_alone_keeps_the_review_approval(self):
        def compared(filename='a.test.ts', patch_text='@@ -1 +1 @@\n-  expect(a).toBe(1)\n+  expect(a).toBe(2)', status='modified',
                     parents=1, state='ahead'):
            return dict(status=state, total_commits=1, commits=[dict(parents=[{}] * parents)],
                        files=[dict(filename=filename, status=status, patch=patch_text)])

        cases = (('a test', compared(), True), ('a fixture', compared('apps/desktop/src/rail/railFixture.tsx'), True),
                 ('source', compared('apps/desktop/src/rail/model.ts'), False),
                 ('main merged in', compared(parents=2), False), ('rewritten head', compared(state='diverged'), False),
                 ('a deleted test', compared(status='removed'), False),
                 ('a dropped assertion', compared(patch_text='@@ -1 +0,0 @@\n-  expect(a).toBe(1)'), False),
                 ('a skipped test', compared(patch_text='@@ -1 +1 @@\n+it.skip("a", () => {})'), False))
        for name, answer, kept in cases:
            with self.subTest(name), patch.object(carry.orders, 'gh', return_value=answer), \
                    patch.object(carry.orders, 'marked', return_value=[verdict('VERDICT:', 'approve')]), \
                    patch.object(carry, 'patch_id', return_value=''), patch.object(carry, 'strip_lint_fixes', return_value=(HEAD, 0)):
                self.assertEqual(carry.carried_approval(dict(number=9, headRefOid=HEAD), 'VERDICT:')[0], JUDGED_HEAD if kept else '')
        reject = [verdict('VERDICT:', 'approve'), verdict('VERDICT:', 'reject', created='2026-11-25T10:00:00Z')]
        with patch.object(carry.orders, 'gh', return_value=compared()), patch.object(carry.orders, 'marked', return_value=reject), \
                patch.object(carry, 'patch_id', return_value=''):
            self.assertEqual(carry.carried_approval(dict(number=9, headRefOid=HEAD), 'VERDICT:'), ('', False))


if __name__ == '__main__':
    unittest.main()
