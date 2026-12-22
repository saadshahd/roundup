"""DF7078b, d-f: feed.py and promote.py run against a fake `gh` on PATH; no network, no real gh."""

import base64
import hashlib
import io
import tarfile
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).parent
FAKE_GH = """#!/usr/bin/env python3
import base64, json, os, pathlib, sys
state = pathlib.Path(os.environ["FAKE_STATE"])
args = sys.argv[1:]
with (state / "calls.log").open("a") as log:
    log.write(" ".join(args) + "\\n")
db = state / "db.json"
data = json.loads(db.read_text())
def save(): db.write_text(json.dumps(data))
def flag(name):
    return args[args.index(name) + 1]
if args[:2] == ["repo", "view"]:
    print("o/r")
elif args[0] == "api":
    path = args[[a.startswith("repos/") for a in args].index(True)]
    if "/actions/artifacts" in path:
        names = [a[5:] for a in args if a.startswith("name=")]
        found = [a for a in data["artifacts"] if not names or a["name"] == names[0]]
        print(json.dumps({"artifacts": found}))
    elif "/actions/workflows/check.yml/runs" in path:
        print(json.dumps({"workflow_runs": data.get("runs", []) if "page=1" in args else []}))
    elif "/contents/crates/storage/migrations/project" in path:
        names = data.get("migrations", {}).get(path.split("ref=")[1])
        if names is None: sys.exit(1)
        print(json.dumps([{"name": n} for n in names]))
    else:
        tag = path.rsplit("/", 1)[1]
        sys.exit(0 if tag in data["releases"] else 1)
elif args[:2] == ["run", "download"]:
    out = pathlib.Path(flag("-D")); out.mkdir(parents=True, exist_ok=True)
    for n, b in data["files"][flag("-n")].items():
        (out / n).write_bytes(base64.b64decode(b))
elif args[:2] == ["release", "create"]:
    tag = args[2]
    if tag in data["releases"]: sys.exit(1)
    data["releases"][tag] = {}
    for f in args[3:]:
        if not f.startswith("-") and os.path.exists(f):
            data["releases"][tag][os.path.basename(f)] = base64.b64encode(open(f, "rb").read()).decode()
    save()
elif args[:2] == ["release", "upload"]:
    for f in args[3:]:
        if os.path.exists(f):
            data["releases"][args[2]][os.path.basename(f)] = base64.b64encode(open(f, "rb").read()).decode()
    save()
elif args[:2] == ["release", "list"]:
    print(json.dumps([{"tagName": t, "publishedAt": "2026-01-01T00:00:00Z"} for t in data["releases"]]))
elif args[:2] == ["release", "view"]:
    print(json.dumps({"assets": [{"name": n} for n in data["releases"][args[2]]]}))
elif args[:2] == ["release", "download"]:
    out = pathlib.Path(flag("-D")); out.mkdir(parents=True, exist_ok=True)
    for n, b in data["releases"][args[2]].items():
        raw = base64.b64decode(b)
        if os.environ.get("FAKE_CORRUPT") and n.endswith(".tar.gz"): raw += b"x"
        (out / n).write_bytes(raw)
elif args[:2] == ["release", "delete"]:
    del data["releases"][args[2]]; save()
elif args[:2] == ["release", "delete-asset"]:
    del data["releases"][args[2]][args[3]]; save()
else:
    sys.exit("fake gh: unhandled " + " ".join(args))
"""


def b64(raw):
    return base64.b64encode(raw).decode()


UUID = "0A1B2C3D-4E5F-6071-8293-A4B5C6D7E8F9"
FAKE_ATOS = '#!/bin/sh\nwhile [ "$1" != "" ]; do case "$1" in -o|-l|-arch) shift 2;; *) echo "fn_$1 (in rupd)"; shift;; esac; done\n'


class Harness(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = pathlib.Path(temp.name)
        self.state = self.root / "state"
        self.state.mkdir()
        (self.root / "bin").mkdir()
        gh = self.root / "bin" / "gh"
        gh.write_text(FAKE_GH)
        gh.chmod(0o755)
        self.db = {"artifacts": [], "files": {}, "releases": {}}
        self.save()

    def save(self):
        (self.state / "db.json").write_text(json.dumps(self.db))

    def load(self):
        return json.loads((self.state / "db.json").read_text())

    def calls(self):
        log = self.state / "calls.log"
        return log.read_text().splitlines() if log.exists() else []

    def artifact(self, n, body=b"stable-bytes", symbols=None):
        name = f"stable-0.1.0-dev.{n}"
        self.db["artifacts"].append({"name": name, "workflow_run": {"id": 100 + n}})
        archive = f"roundup_0.1.0-alpha.{n}_aarch64.app.tar.gz"
        self.db["files"][name] = {
            archive: b64(body),
            archive + ".sig": b64(b"SIG" + str(n).encode() + b"\n"),
        }
        for uuid, raw in (symbols or {}).items():
            self.db["files"][name][f"rupd-{uuid}.dSYM.tar.gz"] = b64(raw)
        self.save()

    def run_script(self, script, *args, **env):
        environ = {
            **os.environ,
            "ROUNDUP_SYMBOLS": str(self.root / "symbols"),
            "PATH": f"{self.root / 'bin'}:{os.environ['PATH']}",
            "FAKE_STATE": str(self.state),
            **env,
        }
        return subprocess.run(
            [sys.executable, str(HERE / script), *args],
            env=environ,
            capture_output=True,
            text=True,
        )

    def promote(self, version, **env):
        return self.run_script("promote.py", version, **env)

    def alpha_feed(self):
        return json.loads(
            base64.b64decode(self.load()["releases"]["alpha"]["latest.json"])
        )


class DevFeed(Harness):
    def test_df7078b_feed_holds_version_url_signature_and_uploads_in_order(self):
        bundle = self.root / "bundle"
        bundle.mkdir()
        name = "roundup-dev_0.1.0-dev.9_aarch64.app.tar.gz"
        (bundle / name).write_bytes(b"new")
        (bundle / (name + ".sig")).write_text("SIGTEXT\n")
        self.db["releases"]["dev"] = {
            "roundup-dev_0.1.0-dev.8_aarch64.app.tar.gz": "",
            "latest.json": "",
        }
        self.save()
        result = self.run_script(
            "feed.py", "publish-dev", "0.1.0-dev.9", "o/r", str(bundle)
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        feed = json.loads(
            base64.b64decode(self.load()["releases"]["dev"]["latest.json"])
        )
        self.assertEqual(feed["version"], "0.1.0-dev.9")
        entry = feed["platforms"]["darwin-aarch64"]
        self.assertEqual(
            entry["url"], f"https://github.com/o/r/releases/download/dev/{name}"
        )
        self.assertEqual(entry["signature"], "SIGTEXT")
        self.assertEqual(
            entry["sha256"], hashlib.sha256(b"new").hexdigest(), "the feed pins the bundle's sha256"
        )
        self.assertEqual(
            sorted(self.load()["releases"]["dev"]), sorted([name, "latest.json"])
        )
        verbs = [" ".join(c.split()[:2]) for c in self.calls()]
        order = [
            verbs.index(v)
            for v in ("release upload", "release view", "release delete-asset")
        ]
        uploads = [i for i, v in enumerate(verbs) if v == "release upload"]
        self.assertEqual(len(uploads), 2)
        self.assertIn(name, self.calls()[uploads[0]])
        self.assertIn("latest.json", self.calls()[uploads[1]])
        self.assertLess(uploads[1], order[2])


class Promote(Harness):
    def test_df7078d_malformed_version_exits_2_with_no_gh_call(self):
        for bad in [
            "0.1.0-dev.0",
            "0.1.0-dev.x",
            "0.1.0-alpha.3",
            "1.0.0",
            "0.1.0-dev.01",
        ]:
            with self.subTest(bad=bad):
                self.assertEqual(self.promote(bad).returncode, 2)
        self.assertEqual(self.run_script("promote.py").returncode, 2)
        self.assertEqual(self.calls(), [])

    def test_df7078d_version_with_no_artifact_exits_3_and_touches_no_release(self):
        self.artifact(4)
        result = self.promote("0.1.0-dev.5")
        self.assertEqual(result.returncode, 3)
        self.assertIn("0.1.0-dev.5", result.stderr)
        self.assertIn("stable-0.1.0-dev.4", result.stderr)
        self.assertEqual([c for c in self.calls() if c.startswith("release")], [])
        self.assertEqual(self.load()["releases"], {})

    def test_df7078e_release_holds_artifact_bytes_and_feed_follows_it(self):
        self.artifact(7, b"\x00bundle\xff")
        result = self.promote("0.1.0-dev.7")
        self.assertEqual(result.returncode, 0, result.stderr)
        releases = self.load()["releases"]
        name = "roundup_0.1.0-alpha.7_aarch64.app.tar.gz"
        self.assertEqual(
            base64.b64decode(releases["v0.1.0-alpha.7"][name]), b"\x00bundle\xff"
        )
        self.assertEqual(
            base64.b64decode(releases["v0.1.0-alpha.7"][name + ".sig"]), b"SIG7\n"
        )
        feed = self.alpha_feed()
        self.assertEqual(feed["version"], "0.1.0-alpha.7")
        entry = feed["platforms"]["darwin-aarch64"]
        self.assertEqual(
            entry["url"],
            f"https://github.com/o/r/releases/download/v0.1.0-alpha.7/{name}",
        )
        self.assertEqual(entry["signature"], "SIG7")
        calls = self.calls()
        created = next(
            i
            for i, c in enumerate(calls)
            if c.startswith("release create v0.1.0-alpha.7")
        )
        uploaded = next(
            i for i, c in enumerate(calls) if c.startswith("release upload alpha")
        )
        self.assertLess(created, uploaded)

    def test_hd8493e_promote_keeps_a_symbol_file_by_uuid(self):
        uuid = "0A1B2C3D-4E5F-6071-8293-A4B5C6D7E8F9"
        self.artifact(7, symbols={uuid: b"dsym-bytes"})
        result = self.promote("0.1.0-dev.7")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            (self.root / "symbols" / f"{uuid}.dSYM.tar.gz").read_bytes(), b"dsym-bytes"
        )
        released = self.load()["releases"]["v0.1.0-alpha.7"]
        self.assertEqual(
            [n for n in released if "dSYM" in n],
            [],
            "the symbols stay out of the release bundle",
        )

    def test_hd8493e_an_artifact_with_no_symbol_file_still_promotes_and_says_so(self):
        self.artifact(7)
        result = self.promote("0.1.0-dev.7")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("no rupd symbol file", result.stderr)

    def test_df7078e_hash_mismatch_exits_4_deletes_release_and_leaves_feed(self):
        self.artifact(7)
        result = self.promote("0.1.0-dev.7", FAKE_CORRUPT="1")
        self.assertEqual(result.returncode, 4)
        releases = self.load()["releases"]
        self.assertNotIn("v0.1.0-alpha.7", releases)
        self.assertNotIn("alpha", releases)

    def test_df7078f_repeat_creates_and_deletes_nothing_and_rewrites_feed(self):
        self.artifact(7)
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 0)
        before = len(self.calls())
        result = self.promote("0.1.0-dev.7")
        self.assertEqual(result.returncode, 0, result.stderr)
        second = self.calls()[before:]
        self.assertEqual(
            [c for c in second if c.startswith(("release create v", "release delete"))],
            [],
        )
        self.assertTrue(any(c.startswith("release upload alpha") for c in second))
        self.assertEqual(self.alpha_feed()["version"], "0.1.0-alpha.7")

    def test_df7078f_differing_hash_exits_5_and_changes_nothing(self):
        self.artifact(7)
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 0)
        self.db = self.load()
        self.db["files"]["stable-0.1.0-dev.7"][
            "roundup_0.1.0-alpha.7_aarch64.app.tar.gz"
        ] = b64(b"other")
        self.save()
        before = self.load()
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 5)
        self.assertEqual(self.load(), before)

    def test_df7078f_older_version_after_newer_points_feed_at_older_release(self):
        self.artifact(7)
        self.artifact(8)
        self.promote("0.1.0-dev.7")
        self.promote("0.1.0-dev.8")
        self.assertEqual(self.alpha_feed()["version"], "0.1.0-alpha.8")
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 0)
        self.assertEqual(self.alpha_feed()["version"], "0.1.0-alpha.7")
        self.assertEqual(
            sorted(k for k in self.load()["releases"] if k.startswith("v")),
            ["v0.1.0-alpha.7", "v0.1.0-alpha.8"],
        )

    def test_df7078f_expired_artifact_rolls_back_from_the_release(self):
        self.artifact(7)
        self.promote("0.1.0-dev.7")
        self.db = self.load()
        self.db["artifacts"][0]["expired"] = True
        self.save()
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 0)


class PromoteLatest(Harness):
    def set_feed(self, tag, version):
        self.db["releases"][tag] = {"latest.json": b64(json.dumps({"version": version}).encode())}
        self.save()

    def fake_soak(self, exit_code=0):
        soak = self.root / "bin" / "fake-soak"
        soak.write_text(
            "#!/usr/bin/env python3\n"
            "import os, pathlib, sys\n"
            "log = pathlib.Path(os.environ['FAKE_STATE']) / 'soak.log'\n"
            "with log.open('a') as f: f.write(' '.join(sys.argv[1:]) + '\\n')\n"
            f"sys.exit({exit_code})\n"
        )
        soak.chmod(0o755)
        return str(soak)

    def soak_calls(self):
        log = self.state / "soak.log"
        return log.read_text().splitlines() if log.exists() else []

    def test_df7078j_dry_run_prints_versions_and_mutates_nothing(self):
        self.set_feed("dev", "0.1.0-dev.9")
        self.set_feed("alpha", "0.1.0-alpha.7")
        self.artifact(9)
        before = self.load()
        result = self.run_script("promote.py", "--latest", "--soak", "--dry-run", ROUNDUP_SOAK=self.fake_soak(1))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("0.1.0-dev.9", result.stdout)
        self.assertIn("0.1.0-alpha.7", result.stdout)
        self.assertIn("stable-0.1.0-dev.9", result.stdout)
        self.assertEqual(self.soak_calls(), [])
        self.assertEqual(self.load(), before)

    def test_df7078j_matching_alpha_exits_0_without_soak_or_mutation(self):
        self.set_feed("dev", "0.1.0-dev.9")
        self.set_feed("alpha", "0.1.0-alpha.9")
        before = self.load()
        result = self.run_script("promote.py", "--latest", "--soak", ROUNDUP_SOAK=self.fake_soak(1))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("0.1.0-alpha.9", result.stdout)
        self.assertEqual(self.soak_calls(), [])
        self.assertEqual(self.load(), before)

    def test_df7078j_soak_failure_aborts_without_creating_or_uploading(self):
        self.set_feed("dev", "0.1.0-dev.9")
        self.artifact(9)
        for code in (1, 2):
            with self.subTest(code=code):
                before = self.load()
                result = self.run_script(
                    "promote.py", "--latest", "--soak", "--seconds", "30", ROUNDUP_SOAK=self.fake_soak(code)
                )
                self.assertEqual(result.returncode, code)
                self.assertEqual(self.load(), before)
                self.assertEqual(
                    [c for c in self.calls() if c.startswith(("release create", "release upload"))],
                    [],
                )
        self.assertEqual(self.soak_calls(), ["--seconds 30.0", "--seconds 30.0"])

    def test_df7078j_soak_pass_promotes_latest_dev_to_alpha(self):
        self.set_feed("dev", "0.1.0-dev.9")
        self.set_feed("alpha", "0.1.0-alpha.7")
        self.artifact(9, b"latest-bytes")
        result = self.run_script("promote.py", "--latest", "--soak", ROUNDUP_SOAK=self.fake_soak(0))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.soak_calls(), [""])
        self.assertEqual(self.alpha_feed()["version"], "0.1.0-alpha.9")
        name = "roundup_0.1.0-alpha.9_aarch64.app.tar.gz"
        self.assertEqual(base64.b64decode(self.load()["releases"]["v0.1.0-alpha.9"][name]), b"latest-bytes")

    def test_df7078j_missing_dev_feed_exits_3(self):
        result = self.run_script("promote.py", "--latest", "--dry-run")
        self.assertEqual(result.returncode, 3)


class Versions(Harness):
    def versions(self):
        return json.loads(base64.b64decode(self.load()["releases"]["alpha"]["versions.json"]))

    def test_u10408a_promote_writes_versions_json_and_backfills_existing_releases(self):
        archive = "roundup_0.1.0-alpha.5_aarch64.app.tar.gz"
        self.db["releases"]["v0.1.0-alpha.5"] = {archive: b64(b"old"), archive + ".sig": b64(b"SIG5\n")}
        self.save()
        self.artifact(7)
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 0)
        listed = self.versions()
        self.assertEqual([e["version"] for e in listed], ["0.1.0-alpha.7", "0.1.0-alpha.5"])
        new, old = listed
        self.assertEqual(
            new["url"], "https://github.com/o/r/releases/download/v0.1.0-alpha.7/roundup_0.1.0-alpha.7_aarch64.app.tar.gz"
        )
        self.assertEqual(new["feed"], "https://github.com/o/r/releases/download/v0.1.0-alpha.7/latest.json")
        self.assertGreater(new["schema"], 0)
        self.assertEqual(old["schema"], 0, "a version whose build cannot be found is refused")
        released = self.load()["releases"]
        feed = json.loads(base64.b64decode(released["v0.1.0-alpha.5"]["latest.json"]))
        self.assertEqual(feed["version"], "0.1.0-alpha.5")
        self.assertEqual(feed["platforms"]["darwin-aarch64"]["signature"], "SIG5")
        self.assertEqual(json.loads(base64.b64decode(released["v0.1.0-alpha.7"]["latest.json"]))["version"], "0.1.0-alpha.7")
        self.assertEqual(self.promote("0.1.0-dev.7").returncode, 0)
        self.assertEqual(self.versions(), listed, "a repeat keeps the same list")

    def test_u10408h_versions_lists_existing_releases_with_no_promote_each_with_its_own_schema(self):
        for n, sha, added in [(5, "sha5", 2), (6, "sha6", 3)]:
            archive = f"roundup_0.1.0-alpha.{n}_aarch64.app.tar.gz"
            self.db["releases"][f"v0.1.0-alpha.{n}"] = {archive: b64(b"old"), archive + ".sig": b64(b"SIG\n")}
            self.db["runs"] = self.db.get("runs", []) + [{"run_number": n, "head_sha": sha}]
            self.db["migrations"] = {**self.db.get("migrations", {}), sha: [f"{i:04}-x.sql" for i in range(added)] + ["README.md"]}
        self.db["releases"]["alpha"] = {"latest.json": b64(b"{}")}
        self.save()
        self.assertEqual(self.run_script("promote.py", "versions").returncode, 0)
        self.assertEqual(
            [(e["version"], e["schema"]) for e in self.versions()],
            [("0.1.0-alpha.6", 13), ("0.1.0-alpha.5", 12)],
            "no promote ran, and each release reads the migrations of the commit it was built from",
        )
        before = len(self.calls())
        self.assertEqual(self.run_script("promote.py", "versions").returncode, 0)
        self.assertEqual([c for c in self.calls()[before:] if c.startswith("release upload")], [], "a file naming every release stays")


class Symbolize(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = pathlib.Path(temp.name)
        (self.root / "symbols").mkdir()
        atos = self.root / "atos"
        atos.write_text(FAKE_ATOS)
        atos.chmod(0o755)

    def sample(self, uuid):
        path = self.root / "hot-sample-1.txt"
        path.write_text(
            f"uuid {uuid}\nload 0x100000000\nthread tokio-rt 3 0x100001010 0x100001020\n"
        )
        return path

    def run_helper(self, sample):
        env = {
            **os.environ,
            "ROUNDUP_SYMBOLS": str(self.root / "symbols"),
            "ATOS": str(self.root / "atos"),
        }
        return subprocess.run(
            [sys.executable, str(HERE / "symbolize.py"), str(sample)],
            env=env,
            capture_output=True,
            text=True,
        )

    def test_hd8493e_symbolize_fails_on_an_unknown_uuid(self):
        result = self.run_helper(self.sample(UUID))
        self.assertEqual(result.returncode, 1)
        self.assertIn(UUID, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_hd8493e_symbolize_names_the_functions_of_a_known_uuid(self):
        body = b"dwarf"
        with tarfile.open(self.root / "symbols" / f"{UUID}.dSYM.tar.gz", "w:gz") as tar:
            info = tarfile.TarInfo("rupd.dSYM/Contents/Resources/DWARF/rupd")
            info.size = len(body)
            tar.addfile(info, io.BytesIO(body))
        result = self.run_helper(self.sample(UUID))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout.splitlines(),
            [
                "thread tokio-rt 3",
                "  fn_0x100001010 (in rupd)",
                "  fn_0x100001020 (in rupd)",
            ],
        )

    def test_ds11670b_symbolize_reads_the_kept_file(self):
        body = b"dwarf"
        kept = self.root / "symbols" / f"{UUID}.dSYM.tar.gz"
        with tarfile.open(kept, "w:gz") as tar:
            info = tarfile.TarInfo("rupd.dSYM/Contents/Resources/DWARF/rupd")
            info.size = len(body)
            tar.addfile(info, io.BytesIO(body))
        result = self.run_helper(self.sample(UUID))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("fn_0x100001010 (in rupd)", result.stdout)

    def test_cb8787e_symbolize_prints_demangled_v0_names(self):
        mangled = "_RNvCs1234_5rupd4main"
        atos = self.root / "atos"
        atos.write_text(f"#!/bin/sh\nprintf '{mangled} (in rupd)\\nplain_c (in rupd)\\n'\n")
        rustfilt = self.root / "rustfilt"
        rustfilt.write_text(f"#!/bin/sh\nsed 's/{mangled}/rupd::main/'\n")
        rustfilt.chmod(0o755)
        body = b"dwarf"
        with tarfile.open(self.root / "symbols" / f"{UUID}.dSYM.tar.gz", "w:gz") as tar:
            info = tarfile.TarInfo("rupd.dSYM/Contents/Resources/DWARF/rupd")
            info.size = len(body)
            tar.addfile(info, io.BytesIO(body))
        sample = self.sample(UUID)
        for tool, expected in [
            (rustfilt, "  rupd::main (in rupd)"),
            (self.root / "absent", f"  {mangled} (in rupd)"),
        ]:
            env = {
                **os.environ,
                "ROUNDUP_SYMBOLS": str(self.root / "symbols"),
                "ATOS": str(atos),
                "RUSTFILT": str(tool),
            }
            result = subprocess.run(
                [sys.executable, str(HERE / "symbolize.py"), str(sample)],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(
                result.stdout.splitlines(),
                ["thread tokio-rt 3", expected, "  plain_c (in rupd)"],
            )

    def test_hd8493e_pack_names_the_archive_by_the_build_uuid(self):
        release = self.root / "release"
        dwarf = release / "rupd.dSYM" / "Contents" / "Resources" / "DWARF"
        dwarf.mkdir(parents=True)
        (dwarf / "rupd").write_text("x")
        out, done = self.run_pack(release)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual([p.name for p in out.iterdir()], [f"rupd-{UUID}.dSYM.tar.gz"])

    def run_pack(self, release):
        (release / "rupd").write_text("")
        dump = self.root / "dwarfdump"
        dump.write_text(f"#!/bin/sh\necho 'UUID: {UUID} (arm64) rupd'\n")
        dump.chmod(0o755)
        out = self.root / "out"
        out.mkdir()
        env = {**os.environ, "DWARFDUMP": str(dump)}
        return out, subprocess.run(
            [
                sys.executable,
                str(HERE / "symbolize.py"),
                "pack",
                str(release),
                str(out),
            ],
            env=env,
            capture_output=True,
            text=True,
        )

    def test_hd8493f_pack_archives_the_folder_a_dsym_symlink_points_to(self):
        release = self.root / "release"
        real = release / "deps" / "rupd-abc.dSYM"
        (real / "Contents" / "Resources" / "DWARF").mkdir(parents=True)
        (real / "Contents" / "Resources" / "DWARF" / "rupd").write_text("dwarf")
        (release / "rupd.dSYM").symlink_to("deps/rupd-abc.dSYM")
        out, done = self.run_pack(release)
        self.assertEqual(done.returncode, 0, done.stderr)
        shutil.copy(next(out.iterdir()), self.root / "symbols" / f"{UUID}.dSYM.tar.gz")
        result = self.run_helper(self.sample(UUID))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("fn_0x100001010 (in rupd)", result.stdout)

    def test_hd8493f_pack_fails_naming_a_dsym_with_no_dwarf_file(self):
        release = self.root / "release"
        (release / "rupd.dSYM" / "Contents" / "Resources" / "DWARF").mkdir(parents=True)
        out, done = self.run_pack(release)
        self.assertEqual(done.returncode, 1)
        self.assertIn("rupd.dSYM", done.stderr)
        self.assertEqual(list(out.iterdir()), [])

    def test_sp8684f_pack_exits_1_on_a_symlinked_or_dwarf_less_dsym(self):
        release = self.root / "release"
        release.mkdir()
        (release / "rupd.dSYM").symlink_to("deps/gone.dSYM")
        out, done = self.run_pack(release)
        self.assertEqual(done.returncode, 1)
        self.assertIn("rupd.dSYM", done.stderr)
        self.assertEqual(list(out.iterdir()), [])

    def test_sp8684f_the_archive_holds_the_dwarf_file(self):
        release = self.root / "release"
        real = release / "deps" / "rupd-abc.dSYM"
        (real / "Contents" / "Resources" / "DWARF").mkdir(parents=True)
        (real / "Contents" / "Resources" / "DWARF" / "rupd").write_text("dwarf")
        (release / "rupd.dSYM").symlink_to("deps/rupd-abc.dSYM")
        out, done = self.run_pack(release)
        self.assertEqual(done.returncode, 0, done.stderr)
        with tarfile.open(next(out.iterdir())) as tar:
            member = tar.getmember("rupd.dSYM/Contents/Resources/DWARF/rupd")
            self.assertTrue(member.isfile())
            self.assertEqual(tar.extractfile(member).read(), b"dwarf")


class SoakTests(unittest.TestCase):
    def test_cb8787h_soak_fails_above_the_bar(self):
        sys.path.insert(0, str(HERE))
        import soak

        def ps(*rows):
            return "\n".join(f"{pid} 1 {time} /Applications/{name}" for pid, time, name in rows)

        window = 30 * 60
        start = soak.read(ps((10, "1:00.00", "roundup"), (11, "2-00:10:00", "rupd"), (12, "0:01", "zsh")))
        self.assertEqual(sorted(start), [10, 11])
        self.assertEqual(start[11][1], 2 * 86400 + 600)

        def run(app, daemon, build=False):
            end = soak.read(ps((10, app, "roundup"), (11, daemon, "rupd")))
            return soak.judge(start, end, window, build)

        code, lines = run("1:10.00", "2-00:10:05")
        self.assertEqual(code, 0, lines)
        self.assertIn("total 15.0 s of 18.0 s allowed in 1800 s", lines)
        code, lines = run("1:10.00", "2-00:10:30")
        self.assertEqual(code, 1)
        self.assertIn("most CPU: rupd 11", lines)
        self.assertEqual(run("1:20.00", "2-00:11:00", build=True)[0], 0)
        self.assertEqual(run("1:40.00", "2-00:20:00", build=True)[0], 1)
        end = soak.read(ps((10, "1:10.00", "roundup")))
        code, lines = soak.judge(start, end, window)
        self.assertEqual((code, lines), (2, ["rupd 11 exited during the window"]))


if __name__ == "__main__":
    unittest.main()
