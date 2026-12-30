"""python3 -m unittest: the nightly run on answers shaped like the registries' own, with a pretend play."""

import hashlib
import io
import json
import shutil
import stat
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import nightly
import sealed
from test_sealed import SPILLS, session

HERE = Path(__file__).resolve().parent
RIVAL = b"#!/bin/sh\necho herdr 0.9.5\n"


def npm(package, latest, *versions):
    """The short form registry.npmjs.org gives for `application/vnd.npm.install-v1+json`."""
    file = package.split("/")[-1]
    return {"name": package, "dist-tags": {"latest": latest, "next": versions[-1]}, "versions": {
        v: {"name": package, "version": v, "dist": {
            "tarball": f"https://registry.npmjs.org/{package}/-/{file}-{v}.tgz", "integrity": "sha512-x"}}
        for v in versions}}


def releases(latest, *versions):
    """herdr.dev/latest.json, cut to what is read."""
    one = {"assets": {f"linux-{m}": f"https://example.invalid/herdr-linux-{m}" for m in ("x86_64", "aarch64", "arm64")},
           "sha256": {f"linux-{m}": hashlib.sha256(RIVAL).hexdigest() for m in ("x86_64", "aarch64", "arm64")}}
    return {"version": latest, "protocol": 22, **one, "releases": {v: {"notes": "", **one} for v in versions}}


ANSWERS = {
    "https://registry.npmjs.org/@anthropic-ai%2fclaude-code":
        npm("@anthropic-ai/claude-code", "2.1.990", "2.1.99", "2.1.352", "2.1.357", "2.1.990", "2.2.0-beta.1", "2.2.1"),
    "https://registry.npmjs.org/@openai%2fcodex":
        npm("@openai/codex", "0.179.0", "0.177.4", "0.179.0", "0.179.0-linux-x64", "0.190.0-alpha.2"),
    "https://herdr.dev/latest.json": releases("0.9.5", "0.9.5", "0.9.4"),
}


class Newest(unittest.TestCase):
    def test_the_makers_latest_unless_held_back(self):
        have = ("2.1.99", "2.1.357", "2.1.358", "2.1.400", "2.2.0-beta.1", "2.3.0")
        for rules, found in (([], "2.1.400"), (["2.1.400"], "2.1.358"), (["2.1.358+"], "2.1.357"), (["2.1.100+"], "2.1.99")):
            self.assertEqual(nightly.newest(have, "2.1.400", rules), found)
        with self.assertRaises(LookupError):
            nightly.newest(have, "2.1.400", ["2.0+"])

    def test_the_committed_list_holds_back_what_must_stay_unseen(self):
        settings = json.loads((HERE / "nightly.json").read_text())
        for name, version, held in (("claude", "2.1.357", False), ("claude", "2.1.358", True), ("claude", "2.2.0", True),
                                    ("codex", "0.179.0", False), ("codex", "0.180.0", True),
                                    ("opencode", "1.19.5", False), ("opencode", "1.19.6", True)):
            self.assertEqual(nightly.skipped(version, settings["skip"][name]), held, (name, version))
        self.assertIs(settings["rivals_in_public_data"], False)

    def test_a_first_night_and_a_first_program_are_no_new_version(self):
        now = {"claude 2": {"name": "claude", "version": "2"}, "codex 1": {"name": "codex", "version": "1"}}
        self.assertEqual(nightly.new_since(None, now), [])
        self.assertEqual(nightly.new_since({"programs": {"claude 1": {"name": "claude", "version": "1"}}}, now), ["claude 2"])


class Night(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(made.cleanup)
        self.root = Path(made.name)
        code = self.root / "code"
        code.mkdir()
        for name in ("sealed.py", "score.py"):
            shutil.copy(HERE / name, code)
        (code / "play.py").write_text(SPILLS)
        for held in (mock.patch.object(sealed, "HERE", code), mock.patch.dict("os.environ", {"HOME": str(self.root)}),
                     mock.patch.object(nightly, "PROGRAMS", {k: nightly.PROGRAMS[k] for k in ("claude",)})):
            held.start()
            self.addCleanup(held.stop)
        self.app = self.root / "app"
        self.app.mkdir()
        (self.app / "rup").write_text("#!/bin/sh\necho rup 0.0.0\n")
        (self.app / "rup").chmod(0o755)
        for version in ("2.1.352", "2.1.357"):
            path = self.root / f"vendors/claude-{version}/node_modules/.bin/claude"
            path.parent.mkdir(parents=True)
            path.write_text(f"#!/bin/sh\necho {version}\n")
            path.chmod(0o755)
        self.sets = {}
        for name, source in (("sessions", "generated"), ("public", "open")):
            self.sets[name] = self.root / name
            self.sets[name].mkdir()
            for n, does in enumerate(("right", "right", "right", "right", "missed", "late")):
                (self.sets[name] / f"{n}.json").write_text(json.dumps(session(does, n) | {"source": source}))
        self.settings = {"skip": {"claude": ["2.1.358+"]}}
        self.asked = []

    def get(self, url):
        self.asked.append(url)
        if url.startswith("https://example.invalid"):
            return RIVAL
        return json.dumps(ANSWERS[url]).encode()

    def night(self, date, *more):
        (self.root / "settings.json").write_text(json.dumps(self.settings))
        said = io.StringIO()
        with redirect_stdout(said):
            self.code = nightly.main([
                "--out", str(self.root / "out"), "--vendors", str(self.root / "vendors"), "--date", date,
                "--app", f"roundup=roundup:{self.app}", "--sessions", str(self.sets["sessions"]),
                "--settings", str(self.root / "settings.json"), *more], self.get)
        self.said = said.getvalue()
        return [json.loads((self.root / f"out/{half}/{date}.json").read_text()) for half in ("private", "public")]

    def test_two_nights(self):
        self.settings["skip"]["claude"] = ["2.1.353+"]
        private, public = self.night("2027-01-01", "--public-sessions", str(self.sets["public"]))
        self.assertEqual((self.code, private["new"], list(private["programs"])), (0, [], ["claude 2.1.352"]), self.said)
        self.settings["skip"]["claude"] = ["2.1.358+"]
        private, public = self.night("2027-01-02", "--public-sessions", str(self.sets["public"]))
        self.assertEqual((public["since"], public["new"]), ("2027-01-01", ["claude 2.1.357"]))
        self.assertIn("claude 2.1.357", self.said)
        self.assertNotIn("2.1.990", self.said + json.dumps(private))
        self.assertEqual({r["app"] for r in private["tables"]["generated"]["rows"]},
                         {"roundup", "herdr", "herdr with its hooks"})
        self.assertEqual([(k, t["score"], t["rows"][0]["sessions"], t["rows"][0]["missed"]) for k, t in public["tables"].items()],
                         [("generated", False, 6, 1), ("public", True, 6, 1)])

    def test_rivals_stay_private_until_the_owner_says_so(self):
        private, public = self.night("2027-01-01")
        self.assertIn("herdr", json.dumps(private))
        self.assertNotIn("herdr", json.dumps(public) + self.said)
        self.assertEqual(stat.S_IMODE((self.root / "out/private/2027-01-01.json").stat().st_mode), 0o600)
        self.assertEqual(stat.S_IMODE((self.root / "out/private").stat().st_mode), 0o700)
        self.settings["rivals_in_public_data"] = "yes"
        self.assertNotIn("herdr", json.dumps(self.night("2027-01-02")[1]))
        self.settings["rivals_in_public_data"] = True
        self.assertIn("herdr", json.dumps(self.night("2027-01-03")[1]))

    def test_no_session_leaves_words_in_the_files(self):
        said = json.dumps(self.night("2027-01-01", "--public-sessions", str(self.sets["public"]))) + self.said
        self.assertNotIn("private-session", said)
        self.assertNotIn("harbour", said)

    def test_generated_sessions_are_refused_as_the_public_set(self):
        with self.assertRaises(SystemExit):
            self.night("2027-01-01", "--public-sessions", str(self.sets["sessions"]))

    def test_an_outage_or_a_wrong_file_leaves_out_one_and_is_told(self):
        ours = self.get
        self.get = lambda url: b"other bytes" if url.startswith("https://example.invalid") else ours(url)
        private, public = self.night("2027-01-01")
        self.assertEqual((self.code, private["problems"], public["problems"]), (1, ["herdr: ValueError"], []))
        self.assertEqual({r["app"] for r in private["tables"]["generated"]["rows"]}, {"roundup"})
        with self.assertRaises(SystemExit), mock.patch.object(self, "get", side_effect=OSError):
            self.night("2027-01-02")


if __name__ == "__main__":
    unittest.main()
