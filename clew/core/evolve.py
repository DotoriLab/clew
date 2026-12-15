"""`/evolve`의 두 단계: 에이전트에게 줄 입력 준비, 제출한 제안 저장. LLM은 부르지 않는다."""

import json
import secrets
from datetime import datetime
from pathlib import Path

from clew.core import cost, lifecycle, pending, proposal, signal_store
from clew.core.paths import AGENTS, inbox_dir
from clew.core.profile_repo import GitError
from clew.core.rules import committed_rules, parse_rule

_INSTRUCTIONS = Path(__file__).with_name("evolve_instructions.md")
_AUTO_MAX_ITEMS = 5
_ERROR_THRESHOLD = 3
_RETRY_THRESHOLD = 5

_ERROR_TEMPLATES: dict[str, tuple[str, str]] = {
    "rate_limit": (
        "{agent}: 한도 오류 반복 시 작업 분할·릴레이 안내",
        "사용 한도 오류(rate_limit)가 반복되면 작업을 작은 단계로 나누고 필요 시 `clew relay`로 다른 에이전트에 인계한다.",
    ),
    "permission": (
        "{agent}: 권한 오류 반복 방지를 위한 사전 확인",
        "권한 오류(permission)가 반복된 경로·명령은 실행 전에 대상 경로와 권한 범위를 먼저 확인한다.",
    ),
    "timeout": (
        "{agent}: 시간 초과 반복 방지를 위한 명령 분할",
        "시간 초과(timeout)가 잦은 명령은 범위를 줄이거나 백그라운드 작업으로 나눠 실행한다.",
    ),
    "file_lock": (
        "{agent}: 파일 잠금(WinError 5/32) 재시도·분리 처리",
        "파일 잠금 오류(file_lock)가 반복되면 실행 중인 프로세스 확인 또는 임시 이름 변경 후 교체로 처리한다.",
    ),
    "shell_syntax": (
        "{agent}: 셸 문법 오류 방지 (PowerShell 5.1 기준)",
        "셸 문법 오류(shell_syntax)가 반복되면 `&&`/`||` 대신 `;`와 `$LASTEXITCODE`를 쓰고 POSIX 플래그를 피한다.",
    ),
    "missing_path": (
        "{agent}: 경로·모듈 누락 사전 확인",
        "경로·모듈 누락(missing_path)이 반복되면 실행 전 대상 파일 존재 여부와 작업 디렉터리를 먼저 확인한다.",
    ),
    "encoding": (
        "{agent}: UTF-8 인코딩 명시",
        "인코딩 오류(encoding)가 반복되면 파일 입출력과 셸 출력에 UTF-8을 명시한다.",
    ),
    "git_conflict": (
        "{agent}: 원격 반영 전 fetch·rebase 확인",
        "git 충돌(git_conflict)이 반복되면 푸시 전 원격 최신 커밋을 먼저 fetch·rebase로 동기화한다.",
    ),
}


def _current_rules() -> list[dict]:
    rules = []
    for name, text in committed_rules():
        try:
            agents, body = parse_rule(text)
        except ValueError:
            continue  # 깨진 규칙은 제안 대상이 아니다. `clew sync`가 알린다.
        rules.append({"id": Path(name).stem, "agents": list(agents), "text": body})
    return rules


def _over_budget() -> list[str]:
    try:
        return [item["agent"] for item in cost.turn_costs() if cost.size_warnings([item])]
    except (OSError, ValueError, GitError):
        return []  # 크기 계산 실패가 제안을 막지 않는다. `clew doctor`가 원인을 알린다.


def prepare(agent: str, now: datetime | None = None) -> str:
    if pending.count_queue() >= pending.CAP:
        return f"큐 가득: 대기 {pending.count_queue()}건. `clew pending`으로 보고 approve 또는 reject한 뒤 다시 실행한다."
    inbox_dir().mkdir(parents=True, exist_ok=True)
    instructions = _INSTRUCTIONS.read_text(encoding="utf-8-sig")
    instructions = instructions.replace("{agent}", agent)
    instructions = instructions.replace("{inbox}", str(inbox_dir() / f"{secrets.token_hex(8)}.json"))
    data = {
        "signals": signal_store.aggregate(agent, now=now),
        "rules": _current_rules(),
        "cleanup": lifecycle.candidates(now) | {"over_budget": _over_budget()},
    }
    return f"{instructions.rstrip()}\n\n## 입력\n\n{json.dumps(data, ensure_ascii=False, indent=1)}"


def submit(path: Path, agent: str, now: datetime | None = None) -> list[str]:
    """건마다 저장 · 거부 1줄. 파일 전체가 틀리면 `proposal.SubmitError`."""
    lines = []
    write_failed = False
    items, used = proposal.read_submission(path)
    for number, item in enumerate(items, 1):
        try:
            built = proposal.build(item, agent, now)
            pending.write(built)
        except ValueError as error:
            lines.append(f"거부: {number} {error}")
        except OSError:
            write_failed = True
            lines.append(f"거부: {number} 쓰기 실패")
        else:
            lines.append(f"저장: {built['id']} {built['summary']}")
    if not write_failed:  # 보수적으로: 저장이 실패한 제출은 사용 기록도 남기지 않는다.
        try:
            lines.append(f"사용 기록: 규칙 {lifecycle.record(used, now)}개")
        except (OSError, ValueError, GitError) as error:
            lines.append(f"경고: 사용 기록을 쓰지 못했다: {error}")  # 저장한 제안의 결과는 알려야 한다.
    lines.append(f"대기 {pending.count_queue()}건")
    return lines


def _auto_candidates_for_agent(
    agent: str,
    agg: dict,
    over_budget: set[str],
) -> list[dict]:
    items: list[dict] = []
    fields = agg.get("fields") if isinstance(agg.get("fields"), dict) else {}
    error_classes = fields.get("error_class") if isinstance(fields.get("error_class"), dict) else {}
    top_err = max(error_classes.items(), key=lambda kv: kv[1], default=(None, 0))
    repeated_total = sum(int(r.get("count", 0)) for r in agg.get("repeated_errors", []))

    if top_err[0] and int(top_err[1]) >= _ERROR_THRESHOLD:
        cls, cnt = str(top_err[0]), int(top_err[1])
        tpl = _ERROR_TEMPLATES.get(cls)
        if tpl:
            summary = tpl[0].format(agent=agent)
            text = f"{tpl[1]} (최근 14일 {cls} {cnt}회 관측)"
            items.append({"op": "append", "summary": summary, "text": text})

    if agent in over_budget:
        items.append({
            "op": "append",
            "summary": f"{agent}: 턴당 지시 파일 토큰 예산 초과 경고 대응",
            "text": "지시 파일과 스킬 설명의 턴당 고정 토큰이 권장 상한을 넘었다. 중복 문구와 장황한 설명을 주기적으로 압축해 컨텍스트 부담을 줄인다.",
        })
    return items


def auto_propose(agents: tuple[str, ...] | list[str] | None = None, now: datetime | None = None) -> list[str]:
    """최근 14일 로컬 신호에서 결정론적으로 규칙 제안을 생성해 `pending/`에 저장한다. LLM 호출 없음."""
    if pending.count_queue() >= pending.CAP:
        return [f"큐 가득: 대기 {pending.count_queue()}건. 기존 제안을 승인·거절한 뒤 다시 실행한다."]

    target_agents = tuple(agents) if agents else AGENTS
    queued = pending.list_queue()
    existing_summaries = {(e.get("agent"), e.get("summary")) for e in queued}
    existing_targets = {
        e.get("payload", {}).get("target")
        for e in queued
        if isinstance(e.get("payload"), dict) and e.get("kind") == "remove"
    }
    existing_texts = [r["text"] for r in _current_rules()] + [
        str(e["payload"].get("text", ""))
        for e in queued
        if isinstance(e.get("payload"), dict) and e["payload"].get("text")
    ]
    over_budget = set(_over_budget())

    created_lines: list[str] = []
    created_count = 0

    for agent in target_agents:
        if created_count >= _AUTO_MAX_ITEMS or pending.count_queue() >= pending.CAP:
            break
        agg = signal_store.aggregate(agent, days=14, now=now)
        for candidate in _auto_candidates_for_agent(agent, agg, over_budget):
            if created_count >= _AUTO_MAX_ITEMS or pending.count_queue() >= pending.CAP:
                break
            if (agent, candidate["summary"]) in existing_summaries:
                continue
            # 이미 승인된 규칙에 핵심 문구가 들어있으면 중복 생성하지 않는다.
            core_phrase = candidate["text"].split(" (")[0]
            if any(core_phrase in body for body in existing_texts):
                continue
            try:
                built = proposal.build(candidate, agent, now=now)
                pending.write(built)
            except (ValueError, OSError):
                continue
            existing_summaries.add((agent, candidate["summary"]))
            created_count += 1
            created_lines.append(f"저장: {built['id']} {built['summary']}")

    # 오래 미사용된 승인 규칙 은퇴 후보 (최대 2건)
    cleanup = lifecycle.candidates(now)
    unused = cleanup.get("unused") if isinstance(cleanup, dict) else []
    removed_added = 0
    for rule_id in (unused or []):
        if removed_added >= 2 or created_count >= _AUTO_MAX_ITEMS or pending.count_queue() >= pending.CAP:
            break
        target = f"rules/{rule_id}.md"
        if target in existing_targets:
            continue
        candidate = {
            "op": "remove",
            "rule": rule_id,
            "summary": f"장기 미사용 규칙({rule_id}) 은퇴 제안",
        }
        try:
            built = proposal.build(candidate, target_agents[0], now=now)
            pending.write(built)
        except (ValueError, OSError):
            continue
        existing_targets.add(target)
        removed_added += 1
        created_count += 1
        created_lines.append(f"저장: {built['id']} {built['summary']}")

    if not created_lines:
        return [f"새 제안 없음: 최근 14일 신호에서 새 후보가 없다. (대기 {pending.count_queue()}건)"]
    created_lines.append(f"대기 {pending.count_queue()}건")
    return created_lines
