"""Self-tests for fixtures.py."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import fixtures


class FixturesTest(unittest.TestCase):
    def test_all_fixtures_are_valid_and_deterministic(self) -> None:
        for name, gen in fixtures.FIXTURES.items():
            with self.subTest(fixture=name):
                a = gen()
                b = gen()
                self.assertEqual(a, b, f"{name} must be deterministic")
                report = fixtures.validate_vt_stream(a)
                self.assertTrue(report["valid"], f"{name} errors: {report['errors']}")
                self.assertEqual(report["bytes"], len(a))
                self.assertEqual(report["sync_2026_open"], report["sync_2026_close"])

    def test_ligatures_and_styles_content(self) -> None:
        text = fixtures.ligatures_and_styles().decode("utf-8")
        for token in ("->", "=>", "!==", ">=", "::", "\x1b[4:1m", "\x1b[4:2m", "\x1b[4:3m", "\x1b[4:5m", "\x1b[9m", "\x1b[48;5;255m", "\x1b[48;2;"):
            self.assertIn(token, text)

    def test_unicode_bidi_emoji_content(self) -> None:
        text = fixtures.unicode_bidi_emoji().decode("utf-8")
        for token in ("مرحبا بالعالم", "日本語テスト", "👨‍👩‍👧‍👦", "👩🏽‍💻", "🏳️‍🌈", "e\u0301", "┌─┬─┐", "└─┴─┘", "\ue0b0", "\ue0a0"):
            self.assertIn(token, text)

    def test_osc_protocol_content(self) -> None:
        raw = fixtures.osc_protocol()
        text = raw.decode("utf-8")
        for token in (
            "\x1b]0;roundup-gpu-verify\x07",
            "\x1b]7;file://localhost/tmp/roundup-verify\x07",
            "\x1b]133;A\x07",
            "\x1b]133;B\x07",
            "\x1b]133;C\x07",
            "\x1b]133;D;0\x07",
            "\x1b]133;D;1\x07",
            "\x1b]7501;",
            "\x1b]7503;",
            "\x1b_Ga=T,",
            "\x1b]52;c;",
            "roundup://agent/275?project=meta-harness",
            "https://example.com/roundup/gpu-terminal?ref=verify#top",
            "Pane.tsx:42:7",
        ):
            self.assertIn(token, text)
        report = fixtures.validate_vt_stream(raw)
        self.assertGreaterEqual(report["osc_count"], 12)
        self.assertGreaterEqual(report["apc_count"], 1)

    def test_flood_and_tui_exact_2mib_and_10k_scrollback(self) -> None:
        raw = fixtures.flood_and_tui()
        self.assertEqual(len(raw), 2 * 1024 * 1024)
        report = fixtures.validate_vt_stream(raw)
        self.assertTrue(report["valid"], f"flood errors: {report['errors']}")
        self.assertGreater(report["sync_2026_open"], 10)
        self.assertEqual(report["sync_2026_open"], report["sync_2026_close"])
        self.assertIn(b"LINE 00001/10000", raw)
        self.assertIn(b"LINE 10000/10000", raw)

    def test_validator_rejects_malformed_sequences(self) -> None:
        self.assertFalse(fixtures.validate_vt_stream(b"\x1b[31")["valid"])
        self.assertFalse(fixtures.validate_vt_stream(b"\x1b]0;unterminated")["valid"])
        self.assertFalse(fixtures.validate_vt_stream(b"\x1b[?2026hhello")["valid"])
        self.assertFalse(fixtures.validate_vt_stream(b"\xff\xfe")["valid"])

    def test_write_fixtures_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            manifest = fixtures.write_fixtures(out)
            self.assertEqual(set(manifest.keys()), set(fixtures.FIXTURES.keys()))
            self.assertTrue((out / "manifest.json").exists())
            for name, entry in manifest.items():
                p = Path(entry["file"])
                self.assertTrue(p.exists())
                self.assertEqual(p.stat().st_size, entry["bytes"])


if __name__ == "__main__":
    unittest.main()
