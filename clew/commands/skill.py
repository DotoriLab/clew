"""`clew skill`: 공용 풀 스킬 목록·목차(--toc)·섹션 슬라이스(--section) 읽기 전용 조회."""

import argparse
import sys

from clew.core import modes, skill_slice


def run(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="clew skill")
    parser.add_argument("name", nargs="?", help="공용 풀 스킬 이름")
    parser.add_argument("--list", action="store_true", help="공용 풀 스킬 목록을 보인다")
    parser.add_argument("--toc", action="store_true", help="스킬 SKILL.md의 헤딩 목차와 절별 토큰을 보인다")
    parser.add_argument("--section", metavar="키워드", help="제목이 일치하는 섹션만 추출해 출력한다")
    args = parser.parse_args(argv)

    if args.list:
        skills = modes.pool_skills()
        print(f"공용 풀 스킬 {len(skills)}개: {', '.join(skills)}" if skills else "공용 풀 스킬 없음")
        return 0
    if not args.name:
        parser.error("스킬 이름 또는 --list가 필요하다.")
    try:
        path = skill_slice.resolve_skill_file(args.name)
        text = path.read_text(encoding="utf-8-sig")
    except (ValueError, FileNotFoundError, OSError) as error:
        print(f"skill 조회 실패: {error}", file=sys.stderr)
        return 1

    if args.section:
        found = skill_slice.extract_sections(text, args.section)
        if not found:
            print(f"일치하는 섹션 없음: {args.section}\n{skill_slice.format_toc(args.name, text)}", file=sys.stderr)
            return 1
        print("\n\n".join(sec.body for sec in found))
        return 0

    print(skill_slice.format_toc(args.name, text))
    return 0
