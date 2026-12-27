#!/usr/bin/env python3
"""T7188: a Rust test run compiles only what it names (`loop/affected.py`), on a fixture tree and Cargo metadata that start no cargo."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "affected", Path(__file__).with_name("affected.py")
)
affected = importlib.util.module_from_spec(spec)
spec.loader.exec_module(affected)

# `alpha`'s library looks for a sibling binary; its test binaries share modules through `mod` and `#[path]`. `beta` has a binary
# and no library. `gamma` depends on `alpha`, `plain` on nothing.
FILES = {
    "crates/alpha/src/lib.rs": "mod util;\nfn lib_probe() {}\n",
    "crates/alpha/src/util.rs": 'fn util_probe() { exe.with_file_name("rup"); }\n',
    "crates/alpha/tests/one.rs": '#[path = "shared/mod.rs"]\nmod shared;\nfn one_probe() {}\n',
    "crates/alpha/tests/two.rs": "mod shared;\nfn two_probe() {}\n",
    "crates/alpha/tests/shared/mod.rs": "mod deep;\nfn shared_probe() {}\n",
    "crates/alpha/tests/shared/deep.rs": "fn deep_probe() {}\n",
    "crates/alpha/tests/solo.rs": "fn solo_probe() {}\n",
    "crates/alpha/tests/orphan/stray.rs": "fn stray_probe() {}\n",
    "crates/alpha/tests/data.json": "{}",
    "crates/beta/src/main.rs": "mod cmd;\nfn main() {}\n",
    "crates/beta/src/cmd.rs": "fn beta_unit() {}\n",
    "crates/beta/tests/spawn.rs": 'const BIN: &str = env!("CARGO_BIN_EXE_beta");\nfn spawn_probe() {}\n',
    "crates/beta/tests/calm.rs": "fn calm_probe() {}\n",
    "crates/gamma/src/lib.rs": "",
    "crates/gamma/tests/leaf.rs": "fn leaf_probe() {}\n",
    "crates/plain/src/lib.rs": "",
    "crates/plain/tests/quiet.rs": "fn quiet_probe() {}\n",
}


def cargo_metadata(root):
    """The `cargo metadata` of the fixture workspace."""

    def package(name, deps=(), lib=False, bins=(), tests=()):
        folder = root / "crates" / name
        targets = (
            [dict(kind=["lib"], name=name, src_path=str(folder / "src/lib.rs"))]
            if lib
            else []
        )
        targets += [
            dict(kind=["bin"], name=bin, src_path=str(folder / "src/main.rs"))
            for bin in bins
        ]
        targets += [
            dict(
                kind=["test"], name=test, src_path=str(folder / "tests" / f"{test}.rs")
            )
            for test in tests
        ]
        return dict(
            name=name,
            manifest_path=str(folder / "Cargo.toml"),
            dependencies=[dict(name=dep, target=None) for dep in deps] + [dict(name="serde", target=None)],
            targets=targets,
        )

    return dict(
        workspace_root=str(root),
        packages=[
            package("alpha", lib=True, tests=["one", "two", "solo"]),
            package("beta", bins=["beta"], tests=["spawn", "calm"]),
            package("gamma", deps=["alpha"], lib=True, tests=["leaf"]),
            package("plain", lib=True, tests=["quiet"]),
        ],
    )


class Fixture(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        for path, text in FILES.items():
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            (self.root / path).write_text(text)
        self.meta = cargo_metadata(self.root)


class Manifests(unittest.TestCase):
    """L89: the crate graph and the features come from the manifests, with no Rust toolchain."""

    def read(self, files):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name).resolve()
        for path, text in files.items():
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).write_text(text)
        return affected.metadata(root)

    def crate(self, name, body="", **files):
        return {f"crates/{name}/Cargo.toml": f'[package]\nname = "{name}"\n{body}', f"crates/{name}/src/lib.rs": ""}

    def test_l89_the_graph_holds_every_kind_of_dependency(self):
        base = '{ path = "../base" }'
        users = {
            "normal": f"[dependencies]\nbase = {base}",
            "dev": f"[dev-dependencies]\nbase = {base}",
            "build": f"[build-dependencies]\nbase = {base}",
            "platform": f"[target.'cfg(windows)'.dependencies]\nbase = {base}",
            "platform_dev": f"[target.'cfg(windows)'.dev-dependencies]\nbase = {base}",
            "renamed": '[dependencies]\nother = { package = "base", path = "../base" }',
            "optional": '[dependencies]\nbase = { path = "../base", optional = true }',
            "shared": "[dependencies]\nbase.workspace = true",
            "shared_renamed": "[dependencies]\nalias.workspace = true",
            "nested": "[dependencies.base]\npath = '../base'",
        }
        files = {"Cargo.toml": '[workspace]\nmembers = ["crates/*"]\nexclude = ["vendor/out"]\n[workspace.dependencies]\n'
                               'base = { path = "crates/base" }\nalias = { package = "base", path = "crates/base" }\nserde = "1"\n'
                               'pool = { path = "pool" }\n',
                 "crates/README.md": "", "vendor/out/Cargo.toml": '[package]\nname = "out"\n',
                 "spare/Cargo.toml": '[package]\nname = "spare"\n', "pool/Cargo.toml": '[package]\nname = "pool"\n',
                 **self.crate("base"),
                 **self.crate("free", "[dependencies]\nserde.workspace = true\nout = { path = '../../vendor/out' }\n"
                                      "spare = { path = '../../spare' }\npool.workspace = true")}
        for name, body in users.items():
            files |= self.crate(name, body)
        graph = affected.workspace(self.read(files))
        self.assertEqual({name for name, (_, deps) in graph.items() if deps == {"base"}}, set(users))
        self.assertEqual(graph["free"], ("crates/free", {"spare", "pool"}))
        self.assertEqual((graph["spare"], graph["pool"]), (("spare", set()), ("pool", set())))
        self.assertNotIn("out", graph)

    def test_l89_the_targets_are_those_cargo_finds(self):
        body = ('[[bin]]\nname = "tool"\npath = "tests/support/tool.rs"\nrequired-features = ["x"]\ntest = false\n'
                '[[test]]\nname = "renamed"\npath = "tests/one.rs"\n[[test]]\nname = "two"\n')
        blank = ("src/main.rs", "src/bin/extra.rs", "src/bin/multi/main.rs", "tests/one.rs", "tests/two.rs", "tests/three.rs",
                 "tests/folder/main.rs", "tests/shared/mod.rs", "tests/support/tool.rs", "tests/.hidden.rs")
        meta = self.read({"Cargo.toml": '[workspace]\nmembers = ["crates/*"]\n', **self.crate("a-b", body),
                          **{f"crates/a-b/{path}": "" for path in blank},
                          **self.crate("manual", "autotests = false\n"), "crates/manual/tests/off.rs": ""})
        found, manual = ({(target["kind"][0], target["name"]): target for target in package["targets"]} for package in meta["packages"])
        self.assertEqual(set(found), {("lib", "a_b"), ("bin", "a-b"), ("bin", "extra"), ("bin", "multi"), ("bin", "tool"),
                                      ("test", "renamed"), ("test", "two"), ("test", "three"), ("test", "folder")})
        self.assertEqual((found["bin", "tool"]["required-features"], found["bin", "tool"]["test"]), (["x"], False))
        self.assertEqual(set(manual), {("lib", "manual")})

    def test_l89_a_feature_is_on_when_a_default_a_feature_or_a_dependency_in_use_asks_for_it(self):
        meta = self.read({"Cargo.toml": '[workspace]\nmembers = ["crates/*"]\n', **self.crate(
            "base", "[features]\ndefault = ['std']\nstd = []\nasked = ['chained']\nchained = []\nforwarded = []\nweak = []\nidle = []\n"),
            **self.crate("quiet", "[features]\ndefault = ['loud']\nloud = []\n"),
            **self.crate("user", "[features]\ndefault = ['base/forwarded', 'lazy?/loud']\nextra = ['dep:lazy', 'base/idle']\n"
                                 "[dependencies]\nlazy = { package = 'quiet', path = '../quiet', optional = true }\n"
                                 "[target.'cfg(windows)'.dev-dependencies]\nbase = { path = '../base', features = ['asked'] }\n"),
            **self.crate("opt", "[features]\ndefault = ['quiet', 'base?/weak']\n[dependencies]\n"
                                "quiet = { path = '../quiet', optional = true, default-features = false }\n"
                                "base = { path = '../base', optional = true }\n"),
            **self.crate("self", "[features]\ndefault = []\ntested = ['loop/untaken']\nuntaken = []\n"
                                 "[dev-dependencies]\nloop = { package = 'self', path = '.', features = ['tested'] }\n")})
        self.assertEqual(affected.resolved_features(meta), {
            "base": {"default", "std", "asked", "chained", "forwarded", "weak"}, "quiet": {"default", "loud"}, "user": {"default"},
            "opt": {"default", "quiet"}, "self": {"default", "tested"}})


class RustTargets(Fixture):
    def ids(self, *ids):
        """The exit code, selection lines and stderr of `rust-targets <ids>`."""
        out, err = io.StringIO(), io.StringIO()
        with patch.object(affected, "metadata", return_value=self.meta), patch.object(
            affected, "ROOT", self.root
        ), contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = affected.rust_targets(list(ids))
        return code, out.getvalue().splitlines(), err.getvalue()

    def test_t7188a_an_id_selects_the_one_target_holding_its_fn(self):
        self.assertEqual(self.ids("one_probe")[:2], (0, ["-p alpha --test one"]))
        self.assertEqual(self.ids("util_probe")[:2], (0, ["-p alpha --lib"]))
        self.assertEqual(self.ids("beta_unit")[:2], (0, ["-p beta --bin beta"]))

    def test_t7188a_a_module_selects_every_binary_that_declares_it(self):
        both = ["-p alpha --test one", "-p alpha --test two"]
        self.assertEqual(self.ids("shared_probe")[:2], (0, both))
        self.assertEqual(self.ids("deep_probe")[:2], (0, both))

    def test_t7188a_ids_select_the_targets_of_each_and_an_id_is_a_name_prefix(self):
        self.assertEqual(
            self.ids("solo_pr", "calm")[:2],
            (0, ["-p alpha --test solo", "-p beta --test calm"]),
        )
        self.assertEqual(
            self.ids("probe")[1], ["-p alpha", "-p beta", "-p gamma", "-p plain"]
        )

    def test_t7188a_an_id_no_target_reads_compiles_every_crate_with_a_notice(self):
        for missing in ("no_such_test", "stray_probe"):
            code, lines, err = self.ids("one_probe", missing)
            self.assertEqual(
                (code, lines), (0, ["-p alpha", "-p beta", "-p gamma", "-p plain"])
            )
            self.assertIn(missing, err)

    def test_t7188a_an_id_that_is_no_rust_name_exits_2_and_selects_nothing(self):
        self.assertEqual(self.ids("one-probe")[:2], (2, []))


class RustAnchors(Fixture):
    def setUp(self):
        super().setUp()
        patched = patch.object(affected, "HELPER_CRATES", ("beta",))
        patched.start()
        self.addCleanup(patched.stop)

    def ids(self, *ids):
        out = io.StringIO()
        with patch.object(affected, "metadata", return_value=self.meta), patch.object(
            affected, "ROOT", self.root
        ), contextlib.redirect_stdout(out):
            self.assertEqual(affected.rust_targets(list(ids)), 0)
        return out.getvalue().splitlines()

    def test_t7188a_a_test_that_starts_a_helper_builds_it_in_the_same_run(self):
        self.assertEqual(self.ids("solo_probe"), ["-p alpha --test solo", "-p beta --test calm"])

    def test_t7188a_no_anchor_joins_a_selection_with_a_library_or_no_helper(self):
        self.assertEqual(self.ids("util_probe"), ["-p alpha --lib"])
        self.assertEqual(self.ids("quiet_probe"), ["-p plain --test quiet"])


class RustSelection(Fixture):
    def rust(self, *changed):
        return affected.rust(list(changed), self.meta, self.root)

    def test_t7188b_a_test_file_selects_its_binaries_not_its_crate(self):
        self.assertEqual(
            self.rust("crates/alpha/tests/solo.rs"), ["-p alpha --test solo"]
        )
        self.assertEqual(
            self.rust("crates/alpha/tests/solo.rs", "crates/beta/tests/calm.rs"),
            ["-p alpha --test solo", "-p beta --test calm"],
        )

    def test_t7188b_a_source_edit_selects_every_test_binary_of_the_crate_and_its_dependants(self):
        chosen = self.rust("crates/alpha/src/lib.rs")
        self.assertEqual(chosen, ["-p alpha", "-p gamma"])
        self.assertFalse([line for line in chosen if "--" in line], "a target flag would leave a binary out")

    def test_t7188b_a_module_file_selects_each_binary_that_declares_it(self):
        self.assertEqual(
            self.rust("crates/alpha/tests/shared/deep.rs"),
            ["-p alpha --test one", "-p alpha --test two"],
        )

    def test_t7188b_any_other_path_keeps_the_crates_and_their_dependants(self):
        self.assertEqual(
            self.rust("crates/alpha/src/util.rs"), ["-p alpha", "-p gamma"]
        )
        self.assertEqual(
            self.rust("crates/alpha/tests/solo.rs", "crates/plain/src/lib.rs"),
            ["-p alpha", "-p gamma", "-p plain"],
        )
        self.assertEqual(
            self.rust("crates/alpha/tests/data.json"), ["-p alpha", "-p gamma"]
        )
        self.assertEqual(self.rust("crates/alpha/tests/solo.rs", "justfile"), "all")

    def test_t7188b_a_test_file_no_binary_reads_keeps_its_crate(self):
        self.assertEqual(
            self.rust("crates/alpha/tests/orphan/stray.rs"), ["-p alpha", "-p gamma"]
        )
        self.assertEqual(
            self.rust("crates/alpha/tests/gone.rs"), ["-p alpha", "-p gamma"]
        )

    def test_t7188b_a_test_file_another_crates_tests_read_keeps_that_crate_too(self):
        with patch.dict(affected.CRATE_READS, {"crates/alpha/tests/solo.rs": ("plain",)}):
            self.assertEqual(
                self.rust("crates/alpha/tests/solo.rs"),
                ["-p alpha", "-p gamma", "-p plain"],
            )


class RustReads(unittest.TestCase):
    """L89: a file outside `crates/` that a Rust source names selects the crate of that source, on the repository itself."""

    NAMED_ONLY = {("agents", "packages/lint/scan.py")}

    def test_l89_a_file_a_rust_source_reads_outside_its_crate_selects_the_crate(self):
        members = affected.workspace(affected.metadata())
        files = set(subprocess.run(["git", "ls-files"], cwd=affected.ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout.splitlines())
        folders = {str(parent) for file in files for parent in Path(file).parents}
        top = {folder for folder in folders if "/" not in folder and not folder.startswith((".", "crates"))}
        missed = set()
        for crate, (folder, _) in members.items():
            for file in (file for file in files if file.startswith(folder + "/") and file.endswith(".rs")):
                for literal in set(re.findall(r'"([\w./-]*/[\w./-]*)"', (affected.ROOT / file).read_text())):
                    for base in ("", "crates", folder, str(Path(file).parent)):
                        path = os.path.normpath(os.path.join(base, literal.lstrip("/")))
                        if path.split("/")[0] not in top or path not in files | folders or folder.startswith(path) or path.startswith(folder + "/"):
                            continue
                        changed = path if path in files else path + "/any"
                        if (crate, path) not in self.NAMED_ONLY and crate not in affected.crates([changed], members):
                            missed.add((crate, file, path))
        self.assertEqual(missed, {("rupd", "crates/rupd/tests/sweep_rupd_harness.rs", path) for path in
                                  ("apps/desktop/src-tauri/tests", "apps/desktop/src-tauri/tests/support/isolated_rupd.rs")})

    def test_l89_a_patched_dependency_selects_every_crate(self):
        self.assertEqual(affected.crates(["vendor/vt100-0.16.2/src/lib.rs"], affected.workspace(affected.metadata())), "all")

    def test_l89_a_lane_adds_the_tests_that_read_every_crates_tests(self):
        meta = affected.metadata()
        lanes = affected.rust_lanes(["apps/desktop/src-tauri/tests/naming.rs"], meta, affected.ROOT, affected.resolved_features(meta))
        self.assertIn("binary_id(=rupd::spawned_daemon)", " | ".join(lane["filter"] for lane in lanes))


class RustHelpers(Fixture):
    """`beta` is the fixture's helper crate: `spawn` starts its binary."""

    def setUp(self):
        super().setUp()
        patched = patch.object(affected, "HELPER_CRATES", ("beta",))
        patched.start()
        self.addCleanup(patched.stop)

    def helpers(self, args):
        return affected.helpers(args.split(), self.meta, self.root)

    def test_t7188c_a_run_that_builds_a_helper_crates_integration_tests_builds_it_no_second_time(self):
        for args in ("--profile default --test-threads 4", "--workspace", "-p beta", "-p beta --test spawn",
                     "-p alpha -p beta"):
            with self.subTest(args=args):
                self.assertEqual(self.helpers(args), [])

    def test_t7188c_a_run_builds_the_helpers_it_reads_and_does_not_compile(self):
        for args in ("-p alpha", "-p alpha --test solo", "-p gamma --test leaf", "-p beta --bin beta --lib -p alpha",
                     "--workspace --exclude beta"):
            with self.subTest(args=args):
                self.assertEqual(self.helpers(args), ["beta"])

    def test_t7188c_a_selection_that_reads_no_helper_builds_none(self):
        for args in ("-p beta --test calm", "-p plain --no-tests pass", "--package=plain --test=quiet quiet_probe"):
            with self.subTest(args=args):
                self.assertEqual(self.helpers(args), [])

    def test_t7188c_the_decision_is_printed(self):
        for package, printed in (("plain", "skip\n"), ("alpha", "-p beta\n")):
            out = io.StringIO()
            with patch.object(affected, "metadata", return_value=self.meta), patch.object(
                affected, "ROOT", self.root
            ), contextlib.redirect_stdout(out):
                self.assertEqual(affected.main(["affected.py", "rust-helpers", "-p", package]), 0)
            self.assertEqual(out.getvalue(), printed)

    def test_t7188c_only_the_terminal_test_core_adds_its_feature(self):
        self.assertEqual(affected.build_args(["rup"]), ["-p", "rup"])
        self.assertEqual(
            affected.build_args(["terminal"]), ["-p", "terminal", "--features", "terminal/test-support"]
        )


class RustContracts(unittest.TestCase):
    def test_contracts_output_is_checked_only_when_the_changed_paths_reach_it(self):
        workspace = {"contracts": ("crates/contracts", set()), "agents": ("crates/agents", {"contracts"})}
        for path, fresh in (
            ("crates/contracts/src/lib.rs", True),
            ("packages/contracts/generated/EventData.ts", True),
            ("justfile", True),
            ("crates/agents/src/lib.rs", False),
            ("crates/agents/tests/launch.rs", False),
        ):
            with self.subTest(path=path):
                reached = affected.crates([path], workspace)
                args = [] if reached == "all" else " ".join(affected.selection([(c, ()) for c in reached])).split()
                self.assertEqual(affected.contracts(args), fresh)


class Ping(Fixture):
    def test_ci7295h_the_ping_runs_when_the_diff_reaches_a_crate_it_starts_or_a_file_it_reads(self):
        (self.root / "crates/alpha/src/util.rs").write_text('#[path = "../tests/shared/deep.rs"]\nmod deep;\n')
        for paths, selected in (("crates/alpha/src/lib.rs", "all"), ("loop/ci-ping.sh", "all"),
                                ("crates/plain/src/lib.rs", []), ("apps/desktop/src/App.tsx", []),
                                ("crates/alpha/tests/solo.rs", []), ("crates/alpha/tests/solo.rs crates/alpha/src/lib.rs", "all"),
                                ("crates/alpha/tests/orphan/stray.rs", "all"), ("crates/alpha/tests/data.json", "all"),
                                ("crates/alpha/tests/shared/deep.rs", "all")):
            with self.subTest(paths=paths), patch.object(affected, "PING_CRATES", {"gamma"}):
                self.assertEqual(affected.ping(paths.split(), self.meta, self.root), selected)


class First(Fixture):
    def test_ci7297b_the_changed_test_files_and_none_else_reach_the_lane(self):
        app = "apps/desktop/src/"
        for name in ("a.test.ts", "b.test.tsx", "c.ts", "gone.test.ts"):
            if name != "gone.test.ts":
                (self.root / app / name).parent.mkdir(parents=True, exist_ok=True)
                (self.root / app / name).write_text("")
        changed = [app + n for n in ("a.test.ts", "b.test.tsx", "c.ts", "gone.test.ts")] + ["crates/alpha/tests/one.rs"]
        with patch.object(affected, "ROOT", self.root):
            self.assertEqual(affected.first(changed), [app + "a.test.ts", app + "b.test.tsx"])
            self.assertEqual(affected.first(["crates/alpha/src/lib.rs"]), [])


class RustLanes(Fixture):
    """CI7297c: `plan` puts each test binary the diff reaches in one lane, or in every slice of one."""

    def lanes(self, changed=None, **seconds):
        path = self.root / affected.RUST_SECONDS
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps({name.replace("__", "::"): value for name, value in seconds.items()}))
        return affected.rust_lanes(changed, self.meta, self.root, {})

    def binaries(self, lanes):
        return [name for lane in lanes for name in re.findall(r"binary_id\(=([^)]+)\)", lane["filter"])]

    def test_ci7297c_a_binary_over_a_lane_is_sliced_and_the_others_share_what_is_left(self):
        lanes = self.lanes(alpha__one=2 * affected.RUST_LANE_S, gamma__leaf=affected.RUST_LANE_S - 10)
        self.assertEqual([(lane["lane"], lane["args"], lane["filter"], lane["slice"]) for lane in lanes[:3]],
                         [(part, "--workspace --test one", "binary_id(=alpha::one)", f"{part}/3") for part in (1, 2, 3)])
        self.assertEqual([lane["slice"] for lane in lanes[3:]], ["1/1", "1/1"])
        self.assertIn("binary_id(=gamma::leaf)", lanes[3]["filter"])

    def test_ci7297c_every_binary_the_diff_reaches_runs_in_one_lane(self):
        everything = self.binaries(self.lanes())
        self.assertEqual(sorted(everything), ["alpha", "alpha::one", "alpha::solo", "alpha::two", "beta::bin/beta", "beta::calm",
                                              "beta::spawn", "gamma", "gamma::leaf", "plain", "plain::quiet"])
        self.assertEqual(sorted(self.binaries(self.lanes(["justfile"]))), sorted(everything))
        self.assertEqual(sorted(self.binaries(self.lanes(["crates/plain/src/lib.rs"]))), ["plain", "plain::quiet"])
        self.assertEqual(self.lanes(["docs/n.md"]), [])

    def test_ci7297c_a_lane_is_windowed_when_its_build_holds_a_crate_that_opens_windows_or_draws_on_the_gpu(self):
        packages = {package["name"]: package for package in self.meta["packages"]}
        packages["gamma"]["dependencies"].append(dict(name="tauri", target=None))
        packages["beta"]["dependencies"].append(dict(name="tauri", target='cfg(target_vendor = "apple")'))
        def windowed(path):
            return [lane["windowed"] for lane in self.lanes([path])]

        self.assertEqual(windowed("crates/gamma/tests/leaf.rs"), [True])
        self.assertEqual(windowed("crates/beta/tests/calm.rs"), [False])
        self.assertEqual(windowed("crates/plain/tests/quiet.rs"), [False])
        self.assertEqual(windowed("crates/plain/src/lib.rs"), [True], "`--workspace --lib` builds every library")
        packages["plain"]["dependencies"].append(dict(name="gpu-renderer", target=None))
        self.assertEqual(windowed("crates/plain/tests/quiet.rs"), [True])

    def test_ci7297c_a_helper_build_brings_none_of_its_own_tests(self):
        with patch.object(affected, "HELPER_CRATES", ("beta",)):
            lanes = self.lanes(["crates/alpha/tests/solo.rs"])
        self.assertEqual([(lane["args"], lane["filter"]) for lane in lanes],
                         [("--workspace --test calm --test solo", "binary_id(=alpha::solo)")])


class Spec(unittest.TestCase):
    def test_spl2_only_a_diff_of_scenarios_alone_is_a_spec(self):
        only = ["scenarios/b.md", "scenarios/a.md"]
        self.assertEqual(affected.spec(only), sorted(only))
        for other in ("loop/affected.py", "docs/n.md", "crates/a/src/lib.rs"):
            with self.subTest(other=other):
                self.assertEqual(affected.spec([*only, other]), [])
        self.assertEqual(affected.spec([]), [])


class RustLane(Fixture):
    """CI7295g: a CI lane builds only the test binaries its nextest profile names that the diff reaches."""

    def lane(self, expression, changed=None, features=None):
        config = self.root / ".config/nextest.toml"
        config.parent.mkdir(exist_ok=True)
        config.write_text(f"[profile.lane]\ndefault-filter = '''{expression}'''\n")
        return affected.lane_args("lane", changed, self.meta, self.root, features or {})

    def test_ci7295g_a_lane_builds_the_binaries_its_profile_names_under_the_workspace(self):
        self.assertEqual(
            self.lane("binary_id(=plain::quiet) | (binary_id(=gamma::leaf) & test(=leaf_probe))"),
            "--workspace --test leaf --test quiet",
        )
        self.assertEqual(self.lane("package(gamma)"), "--workspace --lib --test leaf")

    def test_ci7295g_a_not_lane_takes_every_binary_but_those_it_names_alone(self):
        self.assertEqual(
            self.lane(
                "not (binary_id(=alpha::solo) | binary_id(=beta::bin/beta)"
                " | (binary_id(=alpha::one) & test(=one_probe)))"
            ),
            "--workspace --lib --test calm --test leaf --test one --test quiet --test spawn --test two",
        )

    def test_ci7295g_the_diff_narrows_a_lane_and_a_lane_it_misses_builds_nothing(self):
        named = "binary_id(=alpha::solo) | binary_id(=beta::calm)"
        self.assertEqual(self.lane(named, ["crates/alpha/tests/solo.rs"]), "--workspace --test solo")
        self.assertIsNone(self.lane(named, ["crates/plain/src/lib.rs"]))
        self.assertEqual(self.lane(named, ["justfile"]), "--workspace --test calm --test solo")

    def test_ci7295g_tests_that_start_helpers_build_one_uniquely_named_test_of_each_helper_crate(self):
        with patch.object(affected, "HELPER_CRATES", ("alpha",)):
            self.assertEqual(self.lane("binary_id(=beta::spawn)"), "--workspace --test solo --test spawn")
            self.assertEqual(self.lane("binary_id(=plain::quiet)"), "--workspace --test quiet")
            self.assertEqual(
                self.lane("binary_id(=beta::spawn) | binary_id(=alpha::two)"), "--workspace --test spawn --test two"
            )
            (self.root / "crates/plain/tests/solo.rs").write_text("")
            self.meta["packages"][3]["targets"].append(
                dict(kind=["test"], name="solo", src_path=str(self.root / "crates/plain/tests/solo.rs"))
            )
            self.assertEqual(self.lane("binary_id(=beta::spawn)"), "--workspace --test spawn --test two")

    def test_ci7295g_workspace_lib_builds_helpers_when_an_isolated_crate_changes(self):
        with patch.object(affected, "HELPER_CRATES", ("alpha",)):
            self.assertEqual(
                self.lane(
                    "not (binary_id(=alpha::one) | binary_id(=alpha::two) | binary_id(=alpha::solo))",
                    ["crates/plain/src/lib.rs"],
                ),
                "--workspace --lib --test quiet --test solo",
            )

    def test_ci7295g_a_target_missing_its_required_features_builds_in_no_lane(self):
        self.meta["packages"][1]["targets"][0]["required-features"] = ["export"]
        self.assertIsNone(self.lane("binary_id(=beta::bin/beta)"))
        self.assertEqual(
            self.lane("binary_id(=beta::bin/beta)", features={"beta": {"export"}}), "--workspace --bin beta"
        )

    def test_ci7295g_the_command_prints_nothing_for_a_lane_the_diff_misses(self):
        self.lane("binary_id(=alpha::solo)")
        out = io.StringIO()
        with patch.object(affected, "metadata", return_value=self.meta), patch.object(
            affected, "ROOT", self.root
        ), patch.object(affected, "resolved_features", return_value={}), patch.object(
            affected, "changed_since", return_value=["crates/plain/src/lib.rs"]
        ), contextlib.redirect_stdout(out):
            self.assertEqual(affected.main(["affected.py", "rust-lane", "lane", "HEAD^1"]), 0)
        self.assertEqual(out.getvalue(), "")

    def test_ci9193a_a_lane_adds_a_binary_that_reads_other_tests_only_when_it_can_run_a_test_that_does(self):
        reader = {("alpha", ("--test", "one")): "crates/alpha/tests/one.rs"}
        for named, added in (("binary_id(=alpha::one)", True), ("package(alpha)", True), ("not binary_id(=beta::calm)", True),
                             ("binary_id(=alpha::one) & test(/^one_/)", True), ("binary_id(=alpha::one) & test(/^one::one_/)", True),
                             ("binary_id(=alpha::one) & test(=other)", True), ("binary_id(=alpha::one) & !test(/other/)", True),
                             ("binary_id(=alpha::one) & test(/other/)", False),
                             ("(binary_id(=alpha::one) & test(/other/)) | binary_id(=beta::calm)", False),
                             ("(binary_id(=alpha::one) & test(/other/)) | binary(one)", True)):
            with self.subTest(named=named), patch.object(affected, "TESTS_READERS", reader):
                self.assertEqual("--test one" in (self.lane(named, ["crates/plain/tests/quiet.rs"]) or ""), added)

    def test_ci9193a_mac_runs_for_its_tests_the_ping_and_the_terminal_library_and_for_nothing_else(self):
        config = self.root / ".config/nextest.toml"
        config.parent.mkdir()
        config.write_text("[profile.mac]\ndefault-filter = 'binary_id(=gamma::leaf)'\n")
        def mac(*changed):
            return affected.mac(changed, self.meta, self.root, {})

        self.assertTrue(mac("crates/alpha/src/util.rs"))
        self.assertTrue(mac("tools/ghostty-vt/manifest.json"))
        self.assertTrue(mac(".cargo/config.toml"))
        self.assertFalse(mac("crates/plain/src/lib.rs"))
        with patch.object(affected, "PING_CRATES", {"plain"}):
            self.assertTrue(mac("crates/plain/src/lib.rs"))


APP_FILES = {
    "apps/desktop/src/testing/browserTests.ts": 'const BROWSER_MODULES = ["src/testing/chromePage.ts", "src/testing/appServer.ts"];\n',
    "apps/desktop/src/testing/chromePage.ts": 'import { appServer } from "./appServer.ts";\n',
    "apps/desktop/src/testing/appServer.ts": "export const appServer = 1;\n",
    "apps/desktop/harness.html": '<script type="module" src="/src/testing/harness.tsx"></script>\n',
    "apps/desktop/src/testing/harness.tsx": 'import App from "../App";\n',
    "apps/desktop/src/App.tsx": 'import "./pad/Drawer";\n',
    "apps/desktop/src/pad/page.html": '<script type="module" src="./entry.tsx"></script>\n',
    "apps/desktop/src/pad/entry.tsx": 'import "./Pad";\n',
    "apps/desktop/src/pad/Pad.tsx": "export {};\n",
    "apps/desktop/src/pad/Drawer.tsx": "export {};\n",
    "apps/desktop/src/pad/page.test.ts": 'import { openPage } from "../testing/chromePage";\nopenPage("/src/pad/page.html?x");\n',
    "apps/desktop/src/pad/eval.test.ts": 'import { openPage } from "../testing/chromePage";\nopenPage(`import("/src/pad/Drawer.tsx")`);\n',
    "apps/desktop/src/pad/app.test.ts": 'import { startAppServer } from "../testing/appServer";\n',
}


class Plan(unittest.TestCase):
    """L89: the outputs of `check`'s `plan` job."""

    def plan(self, *changed, base="HEAD^1", rust_base="HEAD^1", **answers):
        def answer(lane, since):
            return answers.get(lane.replace("-", "_"), "") if since else "all"

        with patch.object(affected, "answer", answer), patch.object(affected, "changed_since", return_value=list(changed)):
            return affected.plan(base, rust_base)

    def test_l89_a_diff_that_reaches_nothing_selects_no_lane_and_one_shard(self):
        self.assertEqual(self.plan("docs/n.md"), {"rust": "", "rust_lanes": "", "mac": "", "ping": "", "release": "", "web": "", "web_shards": "[1]",
                                                  "chromium": "", "first": "", "install": ""})

    def test_l89_each_selection_reaches_its_output(self):
        found = self.plan(rust="-p a\n-p b", mac="true", ping="all", release="a.rs", web="/x.ts", web_count="3", chromium="entry\nlint",
                          first="a.test.ts\nb.test.ts")
        self.assertEqual(found, {"rust": "true", "rust_lanes": "", "mac": "true", "ping": "true", "release": "true", "web": "true", "web_shards": "[1, 2, 3]",
                                 "chromium": '["entry","lint"]', "first": "a.test.ts b.test.ts ", "install": ""})

    def test_l89_the_files_no_selector_reads_start_their_lanes(self):
        self.assertEqual(self.plan("tools/contracts/check.py")["rust"], "true")
        captures = self.plan("apps/desktop/src/testing/captures.ts", web_count="2")
        self.assertEqual((captures["web"], captures["web_shards"]), ("true", str(affected.shards("all"))))
        for path in ("loop/install.test.sh", "loop/install-line.test.sh", "install.sh", ".github/workflows/check.yml"):
            self.assertEqual(self.plan(path)["install"], "true", path)
        self.assertEqual(self.plan("tools/install.sh")["install"], "")

    def test_l89_an_experiment_builds_every_crate_and_keeps_the_web_selection(self):
        found = self.plan("docs/n.md", rust_base="")
        self.assertEqual((found["rust"], found["ping"], found["web"]), ("true", "true", ""))
        self.assertEqual(found["rust_lanes"], self.plan(base="", rust_base="")["rust_lanes"])
        self.assertIn("binary_id(=rupd::b21_stopped_door)", found["rust_lanes"])

    def test_l89_no_base_selects_every_lane_and_the_install_line(self):
        found = self.plan(base="", rust_base="", chromium="lint")
        self.assertEqual((found["rust"], found["web"], found["install"]), ("true", "true", "true"))
        self.assertEqual(found["web_shards"], str(affected.shards("all")))


class Release(unittest.TestCase):
    """C9b: the size gate runs where the release `rupd` can read the diff, on manifests and sources that start no cargo."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        needs = {"rupd": '[dependencies]\ncore = { path = "../core" }\n[build-dependencies]\nmaker = { path = "../maker" }\n'
                         '[dev-dependencies]\nprobe = { path = "../probe" }\n', "core": "", "maker": "", "probe": "", "desktop": ""}
        files = {"Cargo.toml": '[workspace]\nmembers = ["crates/*"]\n',
                 "crates/rupd/src/main.rs": "mod run;\n#[cfg(test)]\nmod tests;\n#[cfg(any(test, unix))]\nmod both;\nfn main() {}\n",
                 "crates/rupd/src/run.rs": '#[cfg(test)]\n#[path = "run_checks.rs"]\nmod checks;\n'}
        files |= {f"crates/rupd/src/{name}.rs": "" for name in ("tests", "both", "run_checks")}
        for name, body in needs.items():
            files |= {f"crates/{name}/Cargo.toml": f'[package]\nname = "{name}"\n{body}', f"crates/{name}/src/lib.rs": ""}
        for path, text in files.items():
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            (self.root / path).write_text(text)
        self.reads = lambda *changed: affected.release(changed, affected.metadata(self.root), self.root)

    def test_c9b_a_file_the_release_daemon_can_read_starts_the_size_gate(self):
        read = ["crates/rupd/src/run.rs", "crates/rupd/src/both.rs", "crates/rupd/build.rs", "crates/rupd/assets/page.html",
                "crates/rupd/src/deleted_tests.rs", "crates/core/src/lib.rs", "crates/maker/src/lib.rs", "Cargo.lock",
                "vendor/vte-0.15.0/src/lib.rs", "tools/release/check.py"]
        self.assertEqual(self.reads(*read), read)

    def test_c9b_tests_and_other_crates_leave_the_size_gate_out(self):
        self.assertEqual(self.reads("crates/rupd/src/tests.rs", "crates/rupd/src/run_checks.rs", "crates/rupd/tests/e2e.rs",
                                    "crates/probe/src/lib.rs", "crates/desktop/src/lib.rs", "apps/desktop/src/app/App.tsx"), [])

    def test_c9b_a_file_the_build_read_and_the_selector_leaves_out_fails_the_size_gate(self):
        depfile = self.root / "target/release/rupd.d"
        depfile.parent.mkdir(parents=True)
        read = lambda *paths: depfile.write_text(f"{self.root}/target/release/rupd: " + " ".join(f"{self.root}/{path}" for path in paths))
        with patch.object(affected, "ROOT", self.root), patch.object(affected, "metadata", lambda known=affected.metadata(self.root): known):
            read("crates/rupd/src/run.rs", "crates/rupd/a\\ b.txt", "target/release/build/core/out/made.gz")
            self.assertEqual(affected.release_unselected(depfile), [])
            read("crates/rupd/src/run.rs", "crates/rupd/src/tests.rs", "docs/n.md")
            self.assertEqual(affected.release_unselected(depfile), ["crates/rupd/src/tests.rs", "docs/n.md"])


class Served(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.root = Path(self.dir.name)
        self.addCleanup(self.dir.cleanup)
        self.write(APP_FILES)

    def write(self, files):
        for name, text in files.items():
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text(text)

    def served(self, path):
        return affected.served_tests([f"apps/desktop/src/{path}"], self.root)

    def test_ci7438a_a_page_an_eval_string_and_the_harness_select_the_tests_that_serve_them(self):
        self.assertEqual(self.served("pad/Pad.tsx"), ["apps/desktop/src/pad/page.test.ts"])
        self.assertEqual(self.served("pad/Drawer.tsx"), ["apps/desktop/src/pad/app.test.ts", "apps/desktop/src/pad/eval.test.ts"])
        self.assertEqual(self.served("pad/page.html"), ["apps/desktop/src/pad/page.test.ts"])

    def test_ci7295h_a_chromium_part_runs_only_when_its_inputs_change(self):
        self.write({"apps/desktop/harness.html": '<script src="/src/testing/harness.tsx"></script>',
                    "apps/desktop/src/testing/harness.tsx": 'import "../pad/Pad";\n',
                    "apps/desktop/src/testing/warmChrome.ts": 'import { openPage } from "./chromePage";\n'})
        def parts(*changed):
            return affected.chromium(changed, self.root)

        self.assertEqual(parts("apps/desktop/src/pad/Pad.tsx"), ["browser", "held", "entry"])
        self.assertEqual(parts("apps/desktop/src/testing/chromePage.ts"), ["browser", "held", "entry"])
        self.assertEqual(parts("apps/desktop/src/pad/page.test.ts"), ["entry"])
        self.assertEqual(parts("apps/desktop/src/pad/pad.css"), ["browser", "held", "entry"])
        self.assertEqual(parts("packages/contracts/generated/a.ts"), ["browser", "held", "entry", "lint"])
        self.assertEqual(parts("tools/chromium-faults/observe.py"), ["browser", "held", "faults", "lint"])
        self.assertEqual(parts("crates/rupd/src/lib.rs", "apps/desktop/src-tauri/src/lib.rs"), [])
        self.assertEqual(parts("pnpm-lock.yaml"), ["browser", "held", "faults", "entry", "lint"])

    def test_ci7295a_the_shard_count_adds_the_measured_seconds_of_every_test_the_diff_reaches(self):
        self.write({"apps/desktop/src/pad/plain.test.tsx": 'import "./Pad";\n',
                    "apps/desktop/src/testing/shardDurations.json":
                        '{"src/pad/page.test.ts": 398, "src/pad/plain.test.tsx": 1038, "src/other.test.ts": 9000}'})
        def count(path):
            return affected.web_count([path], self.root)

        self.assertEqual(count("apps/desktop/src/pad/plain.test.tsx"), 1)
        self.assertEqual(count("apps/desktop/src/pad/Pad.tsx"), 2)
        self.assertEqual(count("apps/desktop/vite.config.ts"), "all")

    def test_ci7438b_a_page_that_is_no_file_fails_the_guard_naming_its_test(self):
        self.write({"apps/desktop/src/pad/gone.test.ts": 'import { openPage } from "../testing/chromePage";\nopenPage("/src/pad/gone.html");\n'})
        self.assertEqual(affected.served_problems(self.root), ["apps/desktop/src/pad/gone.test.ts: the page /src/pad/gone.html is no file"])

    def test_ci7438b_a_computed_specifier_fails_the_guard_naming_its_helper(self):
        self.write({"apps/desktop/src/pad/help.ts": 'import { openPage } from "../testing/chromePage";\nopenPage(`import("/src/pad/${name}.tsx")`);\n',
                    "apps/desktop/src/pad/uses.test.ts": 'import "./help";\n'})
        self.assertEqual(affected.served_problems(self.root),
                         ["apps/desktop/src/pad/help.ts: the served module /src/pad/${name}.tsx resolves to no file"])

    def test_ci7438b_a_chrome_test_serving_nothing_fails_unless_listed(self):
        self.write({"apps/desktop/src/pad/bare.test.ts": 'import { openPage } from "../testing/chromePage";\n'})
        self.assertEqual(affected.served_problems(self.root), [
            "apps/desktop/src/pad/bare.test.ts: reaches Chrome and serves no file; list it in UNSERVED with its reason"])
        with patch.dict(affected.UNSERVED, {"apps/desktop/src/pad/bare.test.ts": "a planted reason"}):
            self.assertEqual(affected.served_problems(self.root), [])

    def test_ci7438b_the_web_tests_of_main_pass_the_guard_and_the_names_come_from_browser_tests(self):
        self.assertEqual(affected.served_problems(), [])
        scan = affected.Served(affected.ROOT)
        self.assertEqual(sorted(scan.modules), ["apps/desktop/src/testing/appServer.ts", "apps/desktop/src/testing/chromePage.ts"])
        self.assertTrue(all(reason for reason in affected.UNSERVED.values()))

    def test_ci7438a_a_product_file_a_browser_test_loads_selects_it_on_main(self):
        base = "apps/desktop/src/"
        for changed, tests in {"pads/PadRichEditor.tsx": ("pads/u5561a_browser", "pads/u5575a_browser"),
                               "pads/PadDrawer.tsx": ("pads/p2544a_browser",),
                               "toasts/queue.tsx": ("pads/u5808b_colour_palette_capture", "todos/u3720_real_daemon_owner")}.items():
            out = io.StringIO()
            with patch.object(affected, "changed_since", return_value=[base + changed]), contextlib.redirect_stdout(out):
                self.assertEqual(affected.main(["affected.py", "web", "HEAD^1"]), 0)
            for test in tests:
                self.assertTrue(any(line.startswith(str(affected.ROOT / base / test)) for line in out.getvalue().split("\n")), (changed, test))


if __name__ == "__main__":
    unittest.main()
