"""E14 exercises the observer's evidence boundary, never a product test double."""
import contextlib
import io
import importlib.util
import unittest
from unittest.mock import patch
from types import SimpleNamespace
import json
import tempfile
import subprocess
import shutil
import signal
import os
import time
import sys
from pathlib import Path

spec = importlib.util.spec_from_file_location("observe", Path(__file__).with_name("observe.py"))
observer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(observer)


class E14(unittest.TestCase):
    def test_e14_precise_intervals_only_touch_at_equal_timestamps(self):
        rows = [dict(id=str(i), start=1000, end=2000, real=True) for i in range(4)]
        self.assertEqual(observer.overlap(rows + [dict(id="b21", start=2000, end=3000, real=True)]), 4)
        with self.assertRaisesRegex(ValueError, "5 overlapping"):
            observer.overlap(rows + [dict(id="b21", start=1999.5, end=3000, real=True)])

    def test_e14_missing_lifecycle_or_memory_fails_visibly(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "lane.json").write_text(json.dumps(dict(exit_code=0, started=1000, ended=2000)))
            rows = [dict(id="b21", start=1100, end=1900, real=True)]
            for missing in ("lifecycle.json", "memory.jsonl"):
                with self.subTest(missing=missing):
                    (directory / "lifecycle.json").write_text(json.dumps(rows))
                    (directory / "memory.jsonl").write_text('"not used"')
                    (directory / missing).unlink()
                    with self.assertRaises(FileNotFoundError):
                        observer.evidence(directory)

    def test_e14_memory_must_cover_the_whole_lane(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "lane.json").write_text(json.dumps(dict(exit_code=0, started=1000, ended=2000)))
            (directory / "lifecycle.json").write_text(json.dumps([dict(id="b21", start=1200, end=1800, real=True)]))
            (directory / "memory.jsonl").write_text("".join(json.dumps(dict(at=at, used=used, total=100)) + "\n" for at, used in ((999, 20), (1500, 70), (2001, 40))))
            self.assertEqual(observer.evidence(directory)["peak_runner_bytes"], 70)
            (directory / "memory.jsonl").write_text("".join(json.dumps(dict(at=at, used=70, total=100)) + "\n" for at in (1200, 1800)))
            with self.assertRaisesRegex(ValueError, "does not cover lane"):
                observer.evidence(directory)

    def test_e14_a_stalled_sampler_is_reported_and_does_not_fail_the_lane(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "lane.json").write_text(json.dumps(dict(exit_code=0, started=1000, ended=20000)))
            (directory / "lifecycle.json").write_text(json.dumps([dict(id="b21", start=1200, end=1800, real=True)]))
            (directory / "memory.jsonl").write_text("".join(json.dumps(dict(at=at, used=used, total=100)) + "\n" for at, used in ((999, 20), (1500, 70), (8970, 40), (20001, 30))))
            row = observer.evidence(directory)
            self.assertEqual((row["peak_runner_bytes"], row["max_sample_gap_ms"]), (70, 11031))
            (directory / "memory.jsonl").write_text("".join(json.dumps(dict(at=at, used=used, total=100)) + "\n" for at, used in ((999, 20), (1500, 70), (1400, 40), (20001, 30))))
            with self.assertRaisesRegex(ValueError, "not ordered"):
                observer.evidence(directory)

    def test_e14_failed_lane_cannot_be_reported_as_success(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "lane.json").write_text('{"exit_code": 42}')
            with self.assertRaisesRegex(ValueError, "lane failed with exit 42"):
                observer.evidence(directory)

    def test_e14_web_reporter_keeps_worker_timestamps_on_failure(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory(dir=root / "apps/desktop/scripts/reporting") as temporary:
            directory = Path(temporary)
            fixture = directory / "e14.test.ts"
            fixture.write_text('beforeAll(() => new Promise(resolve => setTimeout(resolve, 20))); test("e14_pass", () => expect(1).toBe(1)); test("e14_failure", () => expect(1).toBe(2));')
            config = directory / "vitest.config.mjs"
            report = directory / "web.json"
            reporter = directory / "reporter.mjs"
            reporter.write_text((root / "tools/e14/reporter.mjs.in").read_text())
            config.write_text("export default " + json.dumps(dict(test=dict(globals=True, include=[str(fixture)], reporters=[str(reporter)]))) + ";")
            result = subprocess.run(["pnpm", "--filter", "desktop", "exec", "vitest", "run", "--config", str(config)], cwd=root, env=dict(os.environ, E14_LIFECYCLE=str(report)), capture_output=True, text=True, timeout=60)
            self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
            module = json.loads(report.read_text())["modules"][0]
            self.assertGreaterEqual(module["duration_ms"], 20)
            rows = module["tests"]
            self.assertEqual([r["status"] for r in rows], ["passed", "failed"])
            self.assertTrue(all(r["end"] >= r["start"] > 0 for r in rows))
            self.assertEqual([len(r["errors"]) for r in rows], [0, 1])
            with self.assertRaisesRegex(ValueError, "web module failed"):
                observer.web_rows(report)

    def test_e14_rust_overlap_uses_precise_execution_intervals(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            report = directory / "junit.xml"
            report.write_text('<testsuites tests="5">' + ''.join(
                f'<testcase classname="rup::real_daemon" name="e12_model_boundary::case{i}" timestamp="2026-10-18T00:00:00.000+00:00" time="0.001"/>'
                for i in range(5)) + '</testsuites>')
            traces = directory / "rust-events"
            traces.mkdir()
            start = 1792281600000
            for i in range(5):
                (traces / f"{i}.json").write_text(json.dumps(dict(
                    id=f"rup::real_daemon::e12_model_boundary::case{i}", start=start + i * 0.1,
                    end=start + (i + 1) * 0.1, exit_code=0, real=True)))
            self.assertEqual(observer.overlap(observer.rust_rows(report)), 1)
            (traces / "4.json").unlink()
            with self.assertRaisesRegex(ValueError, "execution intervals"):
                observer.rust_rows(report)

    def test_l122_a_test_that_passed_on_retry_is_listed_flaky_and_keeps_its_last_interval(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            report = directory / "junit.xml"
            report.write_text('<testsuites tests="2"><testsuite>'
                '<testcase classname="rup::e2e" name="steady" timestamp="2026-10-18T00:00:00.000+00:00" time="0.001"/>'
                '<testcase classname="rup::e2e" name="racy" timestamp="2026-10-18T00:00:00.000+00:00" time="0.001">'
                '<flakyFailure message="x"/></testcase></testsuite></testsuites>')
            events = directory / "rust-events"
            events.mkdir()
            for name, start, code in (("steady", 1, 0), ("racy", 1, 1), ("racy", 2, 0)):
                (events / f"{name}{start}.json").write_text(json.dumps(dict(
                    id=f"rup::e2e::{name}", start=start, end=start + 0.5, exit_code=code, real=False)))
            self.assertEqual([r["start"] for r in observer.rust_rows(report)], [1, 2])
            self.assertEqual(observer.flaky_rust(report), ["rup::e2e::racy"])

    def test_e14_nextest_report_keeps_b21_lifecycle(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            (directory / "src").mkdir()
            (directory / "tests").mkdir()
            package, binary, prefix = observer.RUST_SUITES["required_test_prefix"].split("::")
            (directory / "Cargo.toml").write_text(f'[package]\nname="{package}"\nversion="0.0.0"\nedition="2021"\n')
            (directory / "src/lib.rs").write_text("")
            (directory / "tests" / f"{binary}.rs").write_text(f'#[test] fn {prefix}observer_fixture() {{ std::thread::sleep(std::time::Duration::from_millis(10)); }}')
            report = directory / "junit.xml"
            (directory / ".config").mkdir()
            (directory / ".config/nextest.toml").write_text('[test-groups.real-claude]\nmax-threads = 4\n[[profile.default.overrides]]\nfilter = "all()"\ntest-group = "real-claude"\n')
            config = observer.nextest_config(directory, directory)
            result = subprocess.run(["cargo", "nextest", "run", "--manifest-path", str(directory / "Cargo.toml"), "--config-file", str(config)], env=dict(os.environ, E14_RUST_EVENTS=str(directory / "rust-events")), capture_output=True, text=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            rows = observer.rust_rows(report)
            self.assertEqual(len(rows), 1)
            self.assertEqual(rows[0]["id"], observer.RUST_SUITES["required_test_prefix"] + "observer_fixture")
            self.assertTrue(rows[0]["real"])
            self.assertGreater(rows[0]["end"], rows[0]["start"])
            (directory / "tests" / f"{binary}.rs").write_text(f'#[test] fn {prefix}observer_fixture() {{ panic!("expected failure"); }}')
            for trace in (directory / "rust-events").iterdir():
                trace.unlink()
            failed = subprocess.run(["cargo", "nextest", "run", "--manifest-path", str(directory / "Cargo.toml"), "--config-file", str(config)], env=dict(os.environ, E14_RUST_EVENTS=str(directory / "rust-events")), capture_output=True, text=True, timeout=60)
            self.assertEqual(failed.returncode, 100, failed.stdout + failed.stderr)
            execution = json.loads(next((directory / "rust-events").iterdir()).read_text())
            self.assertNotEqual(execution["exit_code"], 0)
            with self.assertRaisesRegex(ValueError, "failed Rust test"):
                observer.rust_rows(report)

    def test_e14_memory_collector_finishes_only_after_stop(self):
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary) / "memory.jsonl"
            child = subprocess.Popen([sys.executable, str(Path(__file__).with_name("observe.py")), "memory", "--output", str(report)])
            try:
                deadline = time.monotonic() + 5
                while not (report.exists() and len(report.read_text().splitlines()) >= 2):
                    if time.monotonic() > deadline or child.poll() is not None:
                        self.fail("memory collector did not emit samples")
                    time.sleep(.01)
                self.assertFalse(report.with_suffix(".done").exists())
                report.with_suffix(".stop").touch()
                self.assertEqual(child.wait(timeout=5), 0)
                self.assertTrue(report.with_suffix(".done").exists())
                samples = [json.loads(line) for line in report.read_text().splitlines()]
                self.assertTrue(all(0 < s["used"] <= s["total"] for s in samples))
            finally:
                if child.poll() is None:
                    child.terminate()
                    child.wait(timeout=5)

    def test_e14_before_after_report_requires_every_full_lane(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            for side in ("baseline", "head"):
                for lane in ("rust1", "rust2", "web1", "web9"):
                    output = directory / side / lane
                    output.mkdir(parents=True)
                    metadata = dict(exit_code=0, started=1000, ended=2000, elapsed_seconds=1, lane=lane, full=True,
                                    observer={"fixture": "same"}, commit=("a" if side == "baseline" else "b") * 40, cache=dict(description="cold"),
                                    runner=dict(run=None, os="Linux", cpu_count=4, total_memory=100, image="ubuntu24", image_version="same"))
                    (output / "lane.json").write_text(json.dumps(metadata))
                    name = observer.RUST_SUITES["required_test_prefix"] + "fixture" if lane == "rust1" else lane
                    (output / "lifecycle.json").write_text(json.dumps([dict(id=name, start=1100, end=1900, real=lane in ("rust1", "web1"))]))
                    (output / "memory.jsonl").write_text("".join(json.dumps(dict(at=at, used=20, total=100)) + "\n" for at in (999, 1500, 2001)))
            command = [sys.executable, str(Path(__file__).with_name("observe.py")), "compare", str(directory / "baseline"), str(directory / "head")]
            passed = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(passed.returncode, 0, passed.stderr)
            self.assertIn("| head | " + "b" * 40 + " | web9 |", passed.stdout)
            (directory / "head/web9/lane.json").unlink()
            failed = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(failed.returncode, 1)
            self.assertIn("E14 observation FAILED", failed.stderr)
            self.assertNotIn("| head |", failed.stdout)
            shutil.rmtree(directory / "head/web9")
            missing = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(missing.returncode, 1)
            self.assertIn("other lanes: ['web9']", missing.stderr)


class CI5527(unittest.TestCase):
    def invoke(self, elapsed, code=0, modules=None, raw=None, base="origin/main", setup=2, reporting=0):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "lane"
            argv = ["observe.py", "run", "--install-dependencies", "--lane", "web2",
                    "--base", base, "--output", str(output), "--cache-state", "fixture"]
            clock = [0]

            def install(*_args, **_kwargs):
                clock[0] = setup

            if modules is None:
                modules = [dict(id="one.test.ts", state="passed", duration_ms=23,
                                tests=[dict(id="one::test", status="passed", retries=0, repeats=0,
                                            start=1500, end=1500, real=False)])]

            def launch(*_args, **_kwargs):
                clock[0] = elapsed
                if raw != "absent":
                    (output / "web.json").write_text(raw if raw is not None else json.dumps(dict(modules=modules, errors=[])))
                return SimpleNamespace(poll=lambda: code, returncode=code)

            original_report = observer.report_flaky

            def report(*args):
                original_report(*args)
                clock[0] += reporting

            stream = io.StringIO()
            with contextlib.ExitStack() as stack:
                stack.enter_context(patch.object(observer.platform, "platform", return_value="Linux fixture"))
                stack.enter_context(patch.object(observer.platform, "processor", return_value="fixture CPU"))
                stack.enter_context(patch.object(observer.subprocess, "check_output", side_effect=["a" * 40, ""]))
                stack.enter_context(patch.object(observer.subprocess, "Popen", side_effect=launch))
                stack.enter_context(patch.object(observer, "report_flaky", side_effect=report))
                stack.enter_context(patch.object(observer.subprocess, "run", side_effect=install))
                stack.enter_context(patch.object(observer.time, "monotonic", side_effect=lambda: clock[0]))
                stack.enter_context(patch.object(observer.time, "time", return_value=1.5))
                stack.enter_context(contextlib.redirect_stdout(stream))
                stack.enter_context(contextlib.redirect_stderr(stream))
                stack.enter_context(patch.object(sys, "argv", argv))
                result = observer.main()
            return result, stream.getvalue()

    def test_ci5527c_web_budget_controls_the_exit_result(self):
        for elapsed, code, expected in ((719.999, 0, 0), (720, 0, 0), (720.001, 0, 1), (3, 42, 42), (721, 42, 42)):
            for base in ("", "origin/main"):
                with self.subTest(elapsed=elapsed, code=code, base=base):
                    result, diagnostic = self.invoke(elapsed, code, base=base)
                    self.assertEqual(result, expected, diagnostic)

    def test_ci5527c_setup_crossing_the_boundary_fails(self):
        result, diagnostic = self.invoke(721, setup=721)
        self.assertEqual(result, 1, diagnostic)
        self.assertIn("721.000 seconds", diagnostic)

    def test_ci5527c_reporting_crossing_the_boundary_fails(self):
        result, diagnostic = self.invoke(719, reporting=2)
        self.assertEqual(result, 1, diagnostic)
        self.assertIn("721.000 seconds", diagnostic)

    def test_ci5527c_budget_failure_names_the_five_slowest_files(self):
        files = [("z", 12), ("e", 50), ("a", 80), ("c", 50), ("b", 70), ("d", 30)]
        for count, expected in ((6, ["a: 80 ms", "b: 70 ms", "c: 50 ms", "e: 50 ms", "d: 30 ms"]),
                                (2, ["e: 50 ms", "z: 12 ms"])):
            modules = [dict(id=name, state="passed", duration_ms=duration,
                            tests=[dict(id=name, status="passed", retries=0, repeats=0,
                                        start=1500, end=1500, real=False)]) for name, duration in files[:count]]
            with self.subTest(count=count):
                result, diagnostic = self.invoke(720.001, modules=modules)
                self.assertNotEqual(result, 0)
                self.assertIn("web2", diagnostic)
                self.assertIn("720.001", diagnostic)
                self.assertIn("720-second budget", diagnostic)
                self.assertEqual([line.strip() for line in diagnostic.splitlines() if " ms" in line], expected)

    def test_ci5527c_budget_failure_reaches_the_job_summary(self):
        with tempfile.TemporaryDirectory() as temporary:
            summary = Path(temporary) / "summary.md"
            with patch.dict(observer.os.environ, {"GITHUB_STEP_SUMMARY": str(summary)}):
                result, _ = self.invoke(720.001)
            self.assertEqual(result, 1)
            self.assertIn("web2: 720.001 seconds exceeds 720-second budget; slowest files:", summary.read_text())
            self.assertIn("one.test.ts: 23 ms", summary.read_text())

    def test_ci5527c_missing_or_invalid_report_cannot_pass(self):
        for raw, cause in (("absent", "web.json"), ("{", "Expecting property"),
                           ("{}", "modules"), ("null", "not subscriptable"),
                           ('{"modules": [], "errors": []}', "timing evidence")):
            with self.subTest(raw=raw):
                result, diagnostic = self.invoke(1, raw=raw)
                self.assertEqual(result, 1, diagnostic)
                self.assertIn("E14 observation FAILED", diagnostic)
                self.assertIn(cause, diagnostic)
        for duration in (None, -1, float("nan"), "10", True):
            with self.subTest(duration=duration):
                modules = [dict(id="bad.test.ts", state="passed", duration_ms=duration,
                                tests=[dict(id="bad", status="passed", retries=0, repeats=0,
                                            start=1500, end=1500, real=False)])]
                result, diagnostic = self.invoke(1, modules=modules)
                self.assertEqual(result, 1, diagnostic)
                self.assertIn("invalid file duration for bad.test.ts", diagnostic)


class CI3781(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        global build
        spec = importlib.util.spec_from_file_location("build", Path(__file__).with_name("build.py"))
        build = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(build)

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        (self.root / 'src').mkdir()
        (self.root / 'Cargo.toml').write_text('[package]\nname="ci3781-fixture"\nversion="0.1.0"\nedition="2021"\n')
        (self.root / 'src/main.rs').write_text('fn main() {} #[test] fn works() {}')
        self.output = self.root / 'evidence'
        self.env = build.prepare(self.root, self.output, os.environ.copy())

    def test_ci3781_nextest_build_retains_units_and_actual_link_intervals(self):
        result = subprocess.run(['cargo', 'nextest', 'run'], cwd=self.root, env=self.env, capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = build.report(self.output)
        self.assertEqual(report['packages'][0]['package'], 'ci3781-fixture@0.1.0')
        self.assertGreater(report['packages'][0]['unit_seconds'], 0)
        compiled = report['builds'][0]
        self.assertLessEqual(compiled['start'], compiled['cargo_interval']['start'])
        self.assertLess(compiled['cargo_interval']['start'], compiled['cargo_interval']['end'])
        self.assertLessEqual(compiled['cargo_interval']['end'], compiled['end'])
        links = report['builds'][0]['links']
        self.assertTrue(links)
        self.assertTrue(all(row['exit_code'] == 0 and row['end'] > row['start'] for row in links))
        self.assertTrue(any('ci3781_fixture' in row['output'] for row in links))

    def test_ci3781_cargo_run_ends_build_before_running_the_program(self):
        (self.root / 'src/main.rs').write_text('fn main() { std::thread::sleep(std::time::Duration::from_millis(100)); }')
        result = subprocess.run(['cargo', 'run', '--quiet'], cwd=self.root, env=self.env, capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        compiled = build.report(self.output)['builds'][0]
        self.assertLess(compiled['cargo_interval']['end'], compiled['end'] - .05)

    def test_ci3781_failed_link_retains_real_status_and_invalidates_collection(self):
        (self.root / 'src/main.rs').write_text('extern "C" { fn ci3781_missing(); } fn main() { unsafe { ci3781_missing(); } }')
        failed = subprocess.run(['cargo', 'build'], cwd=self.root, env=self.env, capture_output=True, text=True, timeout=30)
        self.assertNotEqual(failed.returncode, 0)
        with self.assertRaisesRegex(ValueError, 'failed Cargo'):
            build.report(self.output)
        record = json.loads(next(self.output.glob('cargo-*/build.json')).read_text())
        self.assertTrue(any(row['exit_code'] != 0 for row in record['links']))

    def test_ci3781_interrupted_collection_stops_only_its_build_descendants(self):
        import psutil
        marker = self.root / 'child-pid'
        (self.root / 'build.rs').write_text('''fn main() {
    let marker = std::path::PathBuf::from(std::env::var("CI3781_CHILD_PID").unwrap());
    let pending = marker.with_extension("pending");
    std::fs::write(&pending, std::process::id().to_string()).unwrap();
    std::fs::rename(&pending, &marker).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(60));
}''')
        with (self.root / 'command.log').open('w') as log:
            child = subprocess.Popen(['cargo', 'build'], cwd=self.root, env=dict(self.env, CI3781_CHILD_PID=str(marker)), stdout=log, stderr=log)
            try:
                deadline = time.monotonic() + 10
                while not marker.exists():
                    if time.monotonic() > deadline or child.poll() is not None:
                        self.fail('build script did not start')
                    time.sleep(.01)
                owned_pid = int(marker.read_text())
                child.send_signal(signal.SIGTERM)
                child.wait(timeout=10)
                self.assertTrue(not psutil.pid_exists(owned_pid) or psutil.Process(owned_pid).status() == psutil.STATUS_ZOMBIE)
                with self.assertRaisesRegex(ValueError, 'failed Cargo'):
                    build.report(self.output)
                record = json.loads(next(self.output.glob('cargo-*/build.json')).read_text())
                self.assertNotEqual(record['exit_code'], 0)
            finally:
                if child.poll() is None:
                    child.send_signal(signal.SIGTERM)
                    child.wait(timeout=10)


class CI3781Reports(unittest.TestCase):
    def test_ci3781_opt_in_refuses_selected_web_and_unhosted_lanes(self):
        for lane, base, runner in [('rust1', 'HEAD^', 'github-hosted'), ('web1', '', 'github-hosted'), ('rust1', '', 'self-hosted'), ('rust1', '', 'local')]:
            with self.subTest(lane=lane, base=base, runner=runner), patch.dict(os.environ, RUNNER_ENVIRONMENT=runner):
                with self.assertRaisesRegex(ValueError, 'unchanged full Rust lane on hosted Linux'):
                    observer.run(SimpleNamespace(build_observation=True, lane=lane, base=base, install_dependencies=False))

    def test_ci3781_compiler_frontends_and_assemblers_are_not_link_intervals(self):
        spec = importlib.util.spec_from_file_location('build', Path(__file__).with_name('build.py'))
        build = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(build)
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)
            directory = output / 'cargo-fixture'
            directory.mkdir()
            (directory / 'build.json').write_text(json.dumps(dict(status='collected', exit_code=0, start=1, end=4, reports=['timing.html'], command=['/bin/cargo', 'build'])))
            (directory / 'timing.html').write_text('const UNIT_DATA = [{"name":"one","version":"1","target":"bin","features":[],"duration":2}]; <td>Profile:</td><td>test</td> <td>Build start:</td><td>2026-10-25T00:00:00Z</td>\nDURATION = 3;')
            (directory / 'cargo.stdout').write_text(json.dumps(dict(reason='compiler-artifact', package_id='one@1', target=dict(name='one'), profile={}, features=[], filenames=['one'], executable='one', fresh=False)) + '\n' + json.dumps(dict(reason='build-finished', success=True)))
            (directory / 'trace.123').write_text(r'1.000000 execve("\x2f\x62\x69\x6e\x2f\x63\x61\x72\x67\x6f", ["\x63\x61\x72\x67\x6f", "\x62\x75\x69\x6c\x64"], 0x0 /* 0 vars */) = 0' + '\n4.000000 +++ exited with 0 +++\n')
            for pid, program in enumerate(('ld', 'cc1', 'as', 'rustc')):
                def quoted(value):
                    return '"' + ''.join(f'\\x{byte:02x}' for byte in value.encode()) + '"'
                args = ', '.join(quoted(value) for value in (program, '-o', 'one'))
                trace = f'2.000000 execve({quoted("/bin/" + program)}, [{args}], 0x0 /* 0 vars */) = 0\n3.000000 +++ exited with 0 +++\n'
                (directory / f'trace.{pid}').write_text(trace)
            links = build.report(output)['builds'][0]['links']
            self.assertEqual([row['executable'] for row in links], ['/bin/ld'])

    def test_ci3781_missing_or_invalid_raw_build_evidence_never_supplies_a_gain(self):
        spec = importlib.util.spec_from_file_location('build', Path(__file__).with_name('build.py'))
        build = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(build)
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)
            directory = output / 'cargo-fixture'
            directory.mkdir()
            html = 'const UNIT_DATA = [{"name":"one","version":"1","target":"bin","features":[],"duration":2}]; <td>Profile:</td><td>test</td> <td>Build start:</td><td>2026-10-25T00:00:00Z</td>\nDURATION = 3;'
            (directory / 'timing.html').write_text(html)
            (directory / 'cargo.stdout').write_text(json.dumps(dict(reason='compiler-artifact', package_id='one@1', target=dict(name='one'), profile={}, features=[], filenames=['one'], executable='one', fresh=False)) + '\n' + json.dumps(dict(reason='build-finished', success=True)))
            valid = dict(status='collected', exit_code=0, start=1, end=4, reports=['timing.html'], links=[])
            trace = r'2.000000 execve("\x2f\x62\x69\x6e\x2f\x6c\x64", ["\x6c\x64", "\x2d\x6f", "\x6f\x6e\x65"], 0x0 /* 0 vars */) = 0' + '\n3.000000 +++ exited with 0 +++\n'
            failures = [
                (dict(valid, reports=[]), trace, 'missing Cargo timing'),
                (dict(valid, reports=['lost.html']), trace, FileNotFoundError),
                (dict(valid, status='interrupted-or-timeout', exit_code=-15), trace, 'failed Cargo'),
                (valid, trace.split('\n')[0], 'missing linker interval'),
                (valid, trace.replace(r'\x6f\x6e\x65', r'\x40\x66\x69\x6c\x65'), 'response file'),
                (valid, '', 'missing raw process trace'),
                (valid, trace.replace(r'\x6f\x6e\x65', r'\x74\x77\x6f'), 'missing linker observation for Cargo artifact'),
                (valid, trace.replace(r'"\x6f\x6e\x65"', '...'), 'truncated exec argv'),
            ]
            for record, raw, error in failures:
                with self.subTest(error=error):
                    (directory / 'build.json').write_text(json.dumps(record))
                    source = directory / 'trace.123'
                    source.write_text(raw)
                    if not raw:
                        source.unlink()
                    if isinstance(error, str):
                        with self.assertRaisesRegex(ValueError, error):
                            build.report(output)
                    else:
                        with self.assertRaises(error):
                            build.report(output)


if __name__ == "__main__":
    unittest.main()
