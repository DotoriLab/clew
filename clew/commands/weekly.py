"""`clew weekly`: 주간 읽기 전용 위생 점검(토큰·대기열·볼트) 및 선택 `--deep` 실행."""

import argparse

from clew.core import evolve_deep, lock, pending, weekly_audit


def run(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="clew weekly")
    parser.add_argument("--stale-days", type=int, default=60, help="노후 노트 기준 일수 (기본 60)")
    parser.add_argument("--deep", action="store_true", help="주간 점검과 함께 `evolve --deep`도 실행")
    parser.add_argument("--schedule-cmd", action="store_true", help="주간 스케줄 등록 명령 예시만 출력")
    args = parser.parse_args(argv)

    if args.schedule_cmd:
        print(weekly_audit.schedule_hint())
        return 0

    print(weekly_audit.format_weekly_digest(stale_days=max(1, args.stale_days)))
    if args.deep:
        with lock.held():
            pending.cleanup()
            print("\n".join(evolve_deep.deep_propose()))
    return 0
