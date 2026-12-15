"""Phase 2 0-토큰 센서 및 단일 프로세스 안전 경고 검증: diff_probe · symbol_pack · safety_policy."""

import io
import json
import tempfile
import time
import unittest
from pathlib import Path

from clew.core import diff_probe, safety_policy, symbol_pack
from clew.core.hooks import token_gate


class DiffProbeTest(unittest.TestCase):
    def test_clean_diff_returns_t0_pass(self):
        diff = (
            "diff --git a/clew/a.py b/clew/a.py\n"
            "+++ b/clew/a.py\n"
            "@@ -1,2 +1,3 @@\n"
            " x = 1\n"
            "+y = 2\n"
        )
        rep = diff_probe.analyze_diff(diff)
        self.assertEqual(rep.tier, "T0")
        self.assertIn("PASS (T0)", diff_probe.format_report(rep))

    def test_detects_test_skip_assertion_drop_and_swallowed_error(self):
        diff = (
            "diff --git a/tests/test_demo.py b/tests/test_demo.py\n"
            "+++ b/tests/test_demo.py\n"
            "@@ -1,4 +1,4 @@\n"
            "+@unittest.skip('later')\n"
            "-self.assertEqual(1, 1)\n"
            "diff --git a/clew/b.py b/clew/b.py\n"
            "+++ b/clew/b.py\n"
            "@@ -1,2 +1,4 @@\n"
            "+except Exception:\n"
            "+    pass\n"
        )
        rep = diff_probe.analyze_diff(diff)
        self.assertEqual(rep.tier, "T2")
        self.assertTrue(any("skip" in s for s in rep.test_weakening))
        self.assertTrue(any("assertion 순감소" in s for s in rep.test_weakening))
        self.assertEqual(len(rep.swallowed_errors), 1)


class SymbolPackTest(unittest.TestCase):
    def test_pack_and_detect_missing_symbol(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mod = root / "mod.py"
            mod.write_text("class A:\n    def keep(self): pass\n    def drop(self): pass\n\ndef top(): pass\n", encoding="utf-8")
            snap = symbol_pack.pack_paths([mod], base_dir=root)
            self.assertEqual(symbol_pack.verify_pack(snap, base_dir=root), [])

            mod.write_text("class A:\n    def keep(self): pass\n\ndef top(): pass\n", encoding="utf-8")
            missing = symbol_pack.verify_pack(snap, base_dir=root)
            self.assertEqual(len(missing), 1)
            self.assertIn("A.drop", missing[0])


class SafetyPolicyTest(unittest.TestCase):
    def test_flags_destructive_and_secret_reads_without_false_positives(self):
        for bad in (
            "git reset --hard HEAD~1",
            "git push --force origin main",
            "rm -rf /tmp_bad && rm -rf ~",
            "echo ok && git reset --hard",
            "rg foo; rm -rf .",
            "Remove-Item -Recurse -Force ./build",
            "cat .env",
            "bat .env.local",
            "python -c \"open('.env').read()\"",
        ):
            with self.subTest(bad=bad):
                self.assertIsNotNone(safety_policy.warn_command(bad))
        for safe in ("git status -s", "echo 'git reset --hard'", "rg 'reset --hard' clew/", "py -3 -m unittest"):
            with self.subTest(safe=safe):
                self.assertIsNone(safety_policy.warn_command(safe))

    def test_token_gate_emits_warn_for_claude_and_antigravity_under_150ms(self):
        payload = json.dumps({"tool_name": "Bash", "tool_input": {"command": "git reset --hard"}})
        buf = io.StringIO()
        t0 = time.perf_counter()
        token_gate.main("claude", payload, buf)
        elapsed_ms = (time.perf_counter() - t0) * 1000
        out = json.loads(buf.getvalue())
        self.assertIn("additionalContext", out["hookSpecificOutput"])
        self.assertNotIn("permissionDecision", out["hookSpecificOutput"])
        self.assertLess(elapsed_ms, 150.0)

        agy_payload = json.dumps({"toolCall": {"name": "run_command", "args": {"CommandLine": "echo ok && git reset --hard"}}})
        agy_buf = io.StringIO()
        token_gate.main("antigravity", agy_payload, agy_buf)
        agy_out = json.loads(agy_buf.getvalue())
        self.assertEqual(agy_out.get("decision"), "allow")
        self.assertIn("안전 경고", agy_out.get("reason", ""))


if __name__ == "__main__":
    unittest.main()
