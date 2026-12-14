"""공용 스킬 저장소(`~/.clew/skills/`) 및 상황별 모드(`clew mode`) 시험."""

import json
import unittest
from pathlib import Path

from tests.test_packs import PackHome
from clew.core import modes, packs, paths


class ModeTest(PackHome):
    def setUp(self):
        super().setUp()
        # 3대 에이전트 모두 프로필에 등록
        profile = self.home / ".clew" / "profile" / "profile.json"
        data = json.loads(profile.read_text(encoding="utf-8"))
        data["agents"] = ["claude", "codex", "antigravity"]
        profile.write_text(json.dumps(data), encoding="utf-8")

        self.roots = [
            self.home / ".claude" / "skills",
            self.home / ".agents" / "skills",
            self.home / ".gemini" / "config" / "skills",
        ]
        for root in self.roots:
            root.mkdir(parents=True, exist_ok=True)

    def _seed_pool_skill(self, name: str, source: str = "local", bundle: str | None = None) -> Path:
        folder = paths.skills_pool_dir() / name
        folder.mkdir(parents=True, exist_ok=True)
        skill_md = folder / "SKILL.md"
        skill_md.write_text(f"---\nname: {name}\ndescription: test {name}\n---\n# {name}\n", encoding="utf-8")
        mark: dict = {
            "v": 1,
            "name": name,
            "source": source,
            "commit": None,
            "license": "MIT",
            "files": {"SKILL.md": packs._sha256(skill_md)},
        }
        if bundle:
            mark["bundle"] = bundle
        (folder / packs.MARK).write_text(json.dumps(mark), encoding="utf-8")
        return folder

    def test_mode_core_plus_minus_and_all_sync_across_all_agents(self):
        self._seed_pool_skill("spec")
        self._seed_pool_skill("frontend-design", source="https://example.invalid/fd.git")
        self._seed_pool_skill("hwpx-core", source="https://example.invalid/hwpx.git", bundle="hwpx-docs")

        # 보호 대상(evolve · 사용자 수동 스킬)은 모드 전환 시 건드리지 않는다
        for root in self.roots:
            (root / "evolve").mkdir(exist_ok=True)
            (root / "evolve" / "SKILL.md").write_text("# evolve\n", encoding="utf-8")
            (root / "my-custom").mkdir(exist_ok=True)
            (root / "my-custom" / "SKILL.md").write_text("# mine\n", encoding="utf-8")

        # 1) core 모드: spec만 켜지고 design/docs는 꺼진다
        code, out = self.call("mode", "core")
        self.assertEqual(code, 0, out)
        self.assertIn("core", out)
        for root in self.roots:
            self.assertTrue((root / "spec" / "SKILL.md").is_file())
            self.assertFalse((root / "frontend-design").exists())
            self.assertFalse((root / "hwpx-core").exists())
            self.assertTrue((root / "evolve" / "SKILL.md").is_file(), "evolve는 보호되어야 한다")
            self.assertTrue((root / "my-custom" / "SKILL.md").is_file(), "비-clew 사용자 스킬은 보호되어야 한다")

        # 2) +ui: core + ui 동시 활성
        code, out = self.call("mode", "+ui")
        self.assertEqual(code, 0, out)
        for root in self.roots:
            self.assertTrue((root / "spec" / "SKILL.md").is_file())
            self.assertTrue((root / "frontend-design" / "SKILL.md").is_file())
            self.assertFalse((root / "hwpx-core").exists())

        # 3) -ui: 다시 core만 남음
        code, out = self.call("mode", "-ui")
        self.assertEqual(code, 0, out)
        for root in self.roots:
            self.assertTrue((root / "spec" / "SKILL.md").is_file())
            self.assertFalse((root / "frontend-design").exists())

        # 4) all: 공용 풀의 모든 스킬 활성
        code, out = self.call("mode", "all")
        self.assertEqual(code, 0, out)
        for root in self.roots:
            self.assertTrue((root / "spec" / "SKILL.md").is_file())
            self.assertTrue((root / "frontend-design" / "SKILL.md").is_file())
            self.assertTrue((root / "hwpx-core" / "SKILL.md").is_file())

    def test_collect_imports_agent_packs_and_synced_skills_without_deleting_synced(self):
        # 에이전트 폴더에 설치된 clew 팩 1개 + synced 버킷 안 디자인 스킬 1개
        agent_skill = self.roots[0] / "anvil"
        agent_skill.mkdir(parents=True)
        (agent_skill / "SKILL.md").write_text("---\ndescription: anvil\n---\n", encoding="utf-8")
        (agent_skill / packs.MARK).write_text(
            json.dumps({
                "v": 1, "name": "anvil", "source": "local", "commit": None,
                "license": "MIT", "files": {"SKILL.md": packs._sha256(agent_skill / "SKILL.md")},
            }),
            encoding="utf-8",
        )
        synced_skill = self.roots[0] / "synced" / "bucket-1" / "impeccable"
        synced_skill.mkdir(parents=True)
        (synced_skill / "SKILL.md").write_text("---\ndescription: impeccable design\n---\n", encoding="utf-8")

        result = modes.collect_to_pool(include_synced=True)
        self.assertIn("anvil", result["collected"])
        self.assertIn("impeccable", result["collected"])
        self.assertTrue((paths.skills_pool_dir() / "anvil" / "SKILL.md").is_file())
        self.assertTrue((paths.skills_pool_dir() / "impeccable" / "SKILL.md").is_file())
        self.assertTrue((synced_skill / "SKILL.md").is_file(), "synced 원본은 삭제하지 않는다")

        # ui 모드를 켜면 Antigravity에도 impeccable이 배포된다
        code, out = self.call("mode", "core", "+ui")
        self.assertEqual(code, 0, out)
        self.assertTrue((self.roots[2] / "impeccable" / "SKILL.md").is_file())

    def test_unknown_mode_returns_error(self):
        code, out = self.call("mode", "nonexistent")
        self.assertEqual(code, 1)
        self.assertIn("알 수 없는 모드", out)

    def test_packs_install_and_remove_stay_in_sync_with_shared_pool(self):
        pack = self.pack(name="demo", agents=["claude", "codex", "antigravity"])
        res = packs.install(pack)
        self.assertEqual(len(res.installed), 3)
        pool_target = paths.skills_pool_dir() / "demo"
        self.assertTrue((pool_target / "SKILL.md").is_file(), "install 시 공용 풀에도 동기화되어야 한다")

        # remove 시 에이전트 폴더 + 공용 풀 모두 정리된다
        removed = packs.remove("demo")
        self.assertEqual(len(removed), 3)
        self.assertFalse(pool_target.exists(), "remove 시 공용 풀에서도 제거되어야 한다")

        # 이후 clew mode all을 실행해도 삭제한 팩이 되살아나지 않는다
        code, out = self.call("mode", "all")
        self.assertEqual(code, 0, out)
        for root in self.roots:
            self.assertFalse((root / "demo").exists(), "삭제한 팩이 mode all로 되살아나면 안 된다")

    def test_routing_table_renders_only_inactive_domains_in_lightweight_mode(self):
        from clew.core import render as clew_render

        self._seed_pool_skill("spec")
        self._seed_pool_skill("frontend-design")
        self._seed_pool_skill("hwpx-core")
        self._seed_pool_skill("sec-audit")

        modes.write_active_modes(["all"])
        self.assertEqual(modes.render_routing_table(), "")

        modes.write_active_modes(["core"])
        table = modes.render_routing_table()
        self.assertIn("## 온디맨드 스킬", table)
        self.assertIn("frontend-design", table)
        self.assertIn("hwpx-core", table)
        self.assertIn("sec-audit", table)
        self.assertNotIn("`spec`", table)

        modes.write_active_modes(["core", "ui"])
        table2 = modes.render_routing_table()
        self.assertNotIn("frontend-design", table2)
        self.assertIn("hwpx-core", table2)

        rendered = clew_render.render("claude", rules=[])
        self.assertIn("## 온디맨드 스킬", rendered)

    def test_compact_english_render_saves_tokens_and_preserves_rules(self):
        from clew.core import cost, render as clew_render

        self._seed_pool_skill("frontend-design")
        modes.write_active_modes(["core"])

        prof_ko = {"orca": {"roles": {"총괄": "Antigravity"}}, "extras": ["clew-sh"]}
        prof_en = {**prof_ko, "compact": True}
        ko_text = clew_render.render("claude", language="ko", rules=[], profile=prof_ko)
        en_text = clew_render.render("claude", language="ko", rules=[], profile=prof_en)

        self.assertIn("Reply in Korean", en_text)
        self.assertIn("## Core Safety", en_text)
        self.assertIn('orca agent send orca_session_id:<자기 ID> "/compact"', en_text)
        self.assertIn("## On-Demand Skills", en_text)
        self.assertIn("frontend-design", en_text)
        self.assertLess(cost.estimate_tokens(en_text), cost.estimate_tokens(ko_text) * 0.65)


if __name__ == "__main__":
    unittest.main()
