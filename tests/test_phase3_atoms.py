"""Phase 3 원자 검증: transcript_scan(무인용 카운트·Jaccard 0.6) · ui_probe_js · vault_search 교훈 우선 정렬."""

import unittest

from clew.core import transcript_scan, ui_probe_js, vault_search


class TranscriptScanTest(unittest.TestCase):
    def test_word_pair_jaccard_and_near_duplicate(self):
        a = "릴리스 작업 시 실행 중인 로컬 앱 설치기 자동 실행 금지"
        b = "릴리스 작업 시 실행 중인 로컬 앱 설치기 실행 금지"
        self.assertGreaterEqual(transcript_scan.word_pair_jaccard(a, b), 0.6)
        self.assertTrue(transcript_scan.is_near_duplicate(a, b))
        self.assertFalse(transcript_scan.is_near_duplicate("커밋 전 시험 실행", "UI 폰트 하한 확인"))

    def test_scan_events_counts_only_and_ignores_policy_noise(self):
        events = [
            {"kind": "user_prompt", "text": "그거 아니라 버튼이 깨진다"},
            {"kind": "user_prompt", "text": "git push 하지 마"},  # 일반 정책 노이즈 → 제외
            {"kind": "tool_result", "tool": "run_command", "ok": False},
            {"kind": "tool_result", "tool": "run_command", "ok": True},
            {"kind": "tool_result", "tool": "read_file", "ok": True, "target_hash": "h1"},
            {"kind": "tool_result", "tool": "read_file", "ok": True, "target_hash": "h1"},
            {"kind": "tool_result", "tool": "read_file", "ok": True, "target_hash": "h1"},
        ]
        summary = transcript_scan.scan_events(events)
        self.assertEqual(summary.user_correction, 1)
        self.assertEqual(summary.fail_then_succeed, 1)
        self.assertEqual(summary.refetch_loop, 1)


class UiProbeJsTest(unittest.TestCase):
    def test_js_payload_contains_defect_checks(self):
        js = ui_probe_js.UI_PROBE_JS
        self.assertIn("horizontal_overflow", js)
        self.assertIn("wrapped_short_button", js)
        self.assertIn("clipped_text", js)


class VaultSearchRankTest(unittest.TestCase):
    def test_rank_lesson_hits_prioritizes_traps_and_decisions(self):
        hits = [
            vault_search.SearchHit("wiki/note.md", "일반 노트", "..."),
            vault_search.SearchHit("project/함정_기록.md", "WinError 5 함정", "..."),
            vault_search.SearchHit("wiki/dead-end.md", "DEAD-END 조사", "..."),
        ]
        ranked = vault_search.rank_lesson_hits(hits)
        self.assertEqual([h.rel_path for h in ranked], [
            "project/함정_기록.md",
            "wiki/dead-end.md",
            "wiki/note.md",
        ])


if __name__ == "__main__":
    unittest.main()
