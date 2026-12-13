"""`clew mode [collect | core | +design | -docs | all]`: 공용 스킬 풀 기반 상황별 모드 전환."""

import sys

from clew.core import lock, modes
from clew.core.profile_repo import GitError


def _print_status() -> int:
    info = modes.status()
    print(f"활성 모드: {', '.join(info['active'])}")
    print(f"공용 스킬 풀 (~/.clew/skills/): {info['pool_count']}개")
    agent_str = " · ".join(f"{a} {n}개" for a, n in info["per_agent"].items())
    print(f"에이전트별 활성 스킬: {agent_str}")
    print("사용 가능 모드:")
    for name, count in info["modes"].items():
        mark = "*" if name in info["active"] or "all" in info["active"] else " "
        print(f"  {mark} {name:10s} ({count}개 정의)")
    print("예시: clew mode core | clew mode core +design | clew mode +docs | clew mode -docs | clew mode all")
    return 0


def run(argv: list[str]) -> int:
    try:
        if not argv:
            return _print_status()
        if argv[0] in ("-h", "--help"):
            print("사용법: clew mode [collect [--include-synced] | <모드> [+모드] [-모드] | all]")
            return 0
        if argv[0] == "collect":
            include_synced = "--include-synced" in argv[1:]
            res = modes.collect_to_pool(include_synced=include_synced)
            print(f"공용 풀 수집 완료: 새로 수집 {len(res['collected'])}개 (건너뜀 {len(res['skipped'])}개)")
            for warning in res["warnings"]:
                print(f"경고: {warning}")
            return 0
        res = modes.apply_modes(argv)
        print(f"활성 모드: {', '.join(res['active'])} (공용 풀 {res['pool_count']}개 기준)")
        print(f"켜짐 반영: {len(res['activated'])}개 · 꺼짐 해제: {len(res['deactivated'])}개")
        for warning in res["warnings"]:
            print(f"경고: {warning}")
        return 0
    except FileNotFoundError as error:
        print(f"mode 실패: {error} (profile이 없으면 `clew init`을 먼저 실행한다)", file=sys.stderr)
    except lock.Busy as error:
        print(error, file=sys.stderr)
    except (OSError, ValueError, GitError) as error:
        print(f"mode 실패: {error}", file=sys.stderr)
    return 1
