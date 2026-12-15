"""Phase 1 원자 검증: FileTransaction 자동 롤백 · skill_slice TOC/섹션 추출 · L0 E1/E2/E3 압축."""

import tempfile
import unittest
from pathlib import Path

from clew.core import cost, render, skill_slice
from clew.core.txn import FileTransaction


class TransactionTest(unittest.TestCase):
    def test_rollback_restores_existing_and_removes_new_files_on_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            existing = root / "a.md"
            created = root / "b.md"
            existing.write_bytes(b"original-a")

            with self.assertRaises(RuntimeError):
                with FileTransaction() as tx:
                    tx.write(existing, b"mutated-a", backup=False)
                    tx.write(created, b"new-b", backup=False)
                    raise RuntimeError("simulated crash")

            self.assertEqual(existing.read_bytes(), b"original-a")
            self.assertFalse(created.exists())

    def test_commit_persists_writes_on_success(self):
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "ok.md"
            with FileTransaction() as tx:
                tx.write(target, b"saved", backup=False)
            self.assertEqual(target.read_bytes(), b"saved")


class SkillSliceTest(unittest.TestCase):
    SAMPLE = (
        "# Title\nIntro\n\n"
        "## First Section\nLine 1\n```md\n## Fake Heading Inside Fence\n```\nLine 2\n\n"
        "### Nested Sub\nDetail\n\n"
        "## Second Section\nTarget body\n"
    )

    def test_toc_ignores_fenced_headings_and_extracts_target_section(self):
        toc = skill_slice.format_toc("demo", self.SAMPLE)
        self.assertIn("First Section", toc)
        self.assertIn("Second Section", toc)
        self.assertNotIn("Fake Heading Inside Fence", toc)

        hits = skill_slice.extract_sections(self.SAMPLE, "second")
        self.assertEqual(len(hits), 1)
        self.assertIn("Target body", hits[0].body)
        self.assertNotIn("Line 1", hits[0].body)

    def test_rejects_path_traversal(self):
        with self.assertRaises(ValueError):
            skill_slice.resolve_skill_file("../secret")


class CompactL0Test(unittest.TestCase):
    def test_l0_includes_evidence_grades_within_token_budget(self):
        en = render.render("claude", language="ko", rules=[], profile={"compact": True})
        self.assertIn("`E1`", en)
        self.assertIn("`E2`", en)
        self.assertIn("`E3`", en)
        self.assertIn("Push back upfront", en)
        self.assertLess(cost.estimate_tokens(en), 1300)


if __name__ == "__main__":
    unittest.main()
