"""Phase 4 자동화 검증: weekly_audit · title_fmt · safety_policy warn/deny 전환 모드."""

import io
import json
import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

from clew.core import safety_policy, title_fmt, weekly_audit
from clew.core.hooks import token_gate


class WeeklyAuditTest(unittest.TestCase):
    def test_scan_vault_hygiene_detects_stale_and_orphans(self):
        with tempfile.TemporaryDirectory() as tmp:
            vault = Path(tmp)
            idx = vault / "index.md"
            linked = vault / "linked.md"
            orphan = vault / "orphan.md"
            idx.write_text("See [[linked]]\n", encoding="utf-8")
            linked.write_text("# Linked\n", encoding="utf-8")
            orphan.write_text("# Orphan\n", encoding="utf-8")

            old_ts = time.time() - 90 * 86_400
            os.utime(orphan, (old_ts, old_ts))

            hyg = weekly_audit.scan_vault_hygiene(vault, stale_days=60)
            self.assertEqual(hyg.total_notes, 3)
            self.assertEqual(hyg.stale_notes, ["orphan.md"])
            self.assertEqual(hyg.orphan_notes, ["orphan.md"])


class TitleFmtTest(unittest.TestCase):
    def test_build_title_format_and_length_cap(self):
        t = title_fmt.build_title("토큰 최적화 및 대시보드 점검", project="wisp", date_str="26-12-15")
        self.assertEqual(t, "[wisp] 토큰 최적화 및 대시보드 점검 26-12-15")
        self.assertLessEqual(len(t), title_fmt.MAX_LEN)

        long_t = title_fmt.build_title("아주 매우 길고 긴 프로젝트 리팩터링 및 아키텍처 전면 개편 작업", project="clew", date_str="26-12-15")
        self.assertLessEqual(len(long_t), title_fmt.MAX_LEN)
        self.assertTrue(long_t.endswith("26-12-15"))


class SafetyModeSwitchTest(unittest.TestCase):
    def test_warn_and_deny_modes_via_env(self):
        payload = json.dumps({"tool_name": "Bash", "tool_input": {"command": "git reset --hard"}})

        with mock.patch.dict(os.environ, {"CLEW_SAFETY_MODE": "warn"}):
            buf = io.StringIO()
            token_gate.main("claude", payload, buf)
            out = json.loads(buf.getvalue())
            self.assertIn("additionalContext", out["hookSpecificOutput"])
            self.assertNotIn("permissionDecision", out["hookSpecificOutput"])

        with mock.patch.dict(os.environ, {"CLEW_SAFETY_MODE": "deny"}):
            buf = io.StringIO()
            token_gate.main("claude", payload, buf)
            out = json.loads(buf.getvalue())
            self.assertEqual(out["hookSpecificOutput"]["permissionDecision"], "deny")

        with mock.patch.dict(os.environ, {"CLEW_SAFETY_MODE": "off"}):
            self.assertEqual(safety_policy.resolve_mode(), "off")
            buf = io.StringIO()
            token_gate.main("claude", payload, buf)
            self.assertEqual(buf.getvalue(), "")


if __name__ == "__main__":
    unittest.main()
