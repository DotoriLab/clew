"""에이전트 융합 심화 진화(`clew evolve --deep`): 14일 신호·현재 규칙을 경량 로컬 CLI에 1회 넘겨 중복 없는 제안만 저장."""

import json
import os
import re
import shutil
import subprocess
from datetime import datetime
from pathlib import Path

from clew.core import evolve, lifecycle, pending, proposal, signal_store
from clew.core.paths import AGENTS

_DEEP_MAX_ITEMS = 3
_CLI_TIMEOUT = 60
_JSON_FENCE = re.compile(r"```(?:json)?\s*(\{.*?\})\s*```", re.S)

_DEEP_PROMPT_HEADER = """You are a strict rule-evolution reviewer for `clew`.
Analyze the 14-day cross-agent signal summary and current personal rules below.
Return ONLY valid JSON matching this exact schema (no prose, no markdown outside JSON):
{"v": 1, "agent_proposals": [
  {"agent": "claude|codex|antigravity", "op": "append|replace|remove", "rule": "<id only for replace/remove>", "summary": "<Korean 1-line <=120 chars>", "text": "<Korean concise rule text; omit for remove>"}
]}

Strict constraints:
1. Prefer returning {"v": 1, "agent_proposals": []} over low-value or redundant rules.
2. NEVER propose rules already covered by clew core defaults: secrets/emails ban, approval before commit/push/delete, Korean reply, scope check, cause->fix->verify, 3-fail stop, minimal diff, multi-agent direct verification.
3. Propose at most 3 high-signal, concrete improvements (specific recurring error_class, over_budget trimming, or cleanup of unused/duplicate personal rules).
4. NEVER include file paths, usernames, emails, secrets, project/company names, or session IDs.
5. Never weaken core safety rules; never use '#' headings in rule text.
"""


def _build_payload(target_agents: tuple[str, ...], now: datetime | None = None) -> dict:
    return {
        "signals_by_agent": {
            agent: signal_store.aggregate(agent, days=14, now=now)
            for agent in target_agents
        },
        "current_personal_rules": evolve._current_rules(),
        "cleanup": lifecycle.candidates(now) | {"over_budget": evolve._over_budget()},
        "queued_summaries": [
            {"agent": e.get("agent"), "summary": e.get("summary")}
            for e in pending.list_queue()
        ],
    }


def _find_cli() -> tuple[str, list[str]] | None:
    """읽기 전용 1회 호출용 경량 로컬 CLI를 찾는다."""
    claude = shutil.which("claude")
    if claude:
        return (
            "claude-haiku",
            [claude, "-p", "--model", "haiku", "--tools", "", "--no-session-persistence", "--output-format", "text"],
        )
    codex = shutil.which("codex")
    if codex:
        return ("codex-ro", [codex, "exec", "--sandbox", "read-only", "-"])
    return None


def _run_cli(cmd: list[str], prompt: str, timeout: int = _CLI_TIMEOUT) -> str:
    kwargs: dict = {
        "input": prompt,
        "capture_output": True,
        "encoding": "utf-8",
        "errors": "replace",
        "timeout": timeout,
    }
    if os.name == "nt":
        kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
    done = subprocess.run(cmd, **kwargs)
    if done.returncode != 0:
        err = (done.stderr or done.stdout or "").strip().splitlines()
        detail = err[0][:120] if err else f"exit {done.returncode}"
        raise RuntimeError(detail)
    return done.stdout


def _extract_json(raw: str) -> dict:
    text = raw.strip()
    if not text:
        raise ValueError("빈 응답")
    match = _JSON_FENCE.search(text)
    if match:
        text = match.group(1)
    else:
        start = text.find("{")
        end = text.rfind("}")
        if start != -1 and end > start:
            text = text[start : end + 1]
    data = json.loads(text)
    if not isinstance(data, dict):
        raise ValueError("최상위 JSON 객체가 아니다")
    return data


def deep_propose(
    agents: tuple[str, ...] | list[str] | None = None,
    now: datetime | None = None,
    runner=None,
) -> list[str]:
    """로컬 경량 LLM으로 14일 신호·현재 규칙을 교차 분석해 중복 없는 제안만 `pending/`에 저장한다."""
    if pending.count_queue() >= pending.CAP:
        return [f"큐 가득: 대기 {pending.count_queue()}건. 기존 제안을 승인·거절한 뒤 다시 실행한다."]

    target_agents = tuple(agents) if agents else AGENTS
    payload = _build_payload(target_agents, now=now)
    prompt = f"{_DEEP_PROMPT_HEADER}\n## Input\n{json.dumps(payload, ensure_ascii=False, indent=1)}\n"

    if runner is not None:
        backend, raw_out = runner(prompt)
    else:
        found = _find_cli()
        if not found:
            return ["AI 심화 분석 불가: 로컬 claude/codex CLI 없음 (채팅에서 `/evolve`를 실행하세요)"]
        backend, cmd = found
        try:
            raw_out = _run_cli(cmd, prompt)
        except (OSError, subprocess.TimeoutExpired, RuntimeError) as error:
            return [f"AI 심화 분석 실패({backend}): {error} (채팅에서 `/evolve`를 실행하세요)"]

    try:
        parsed = _extract_json(raw_out)
    except (ValueError, json.JSONDecodeError) as error:
        return [f"AI 심화 분석 응답 파싱 실패({backend}): {error}"]

    items = parsed.get("agent_proposals")
    if not isinstance(items, list):
        return [f"AI 심화 분석 완료({backend}): 새 제안 없음 · 대기 {pending.count_queue()}건"]

    queued = pending.list_queue()
    existing_summaries = {(e.get("agent"), e.get("summary")) for e in queued}
    lines: list[str] = []
    saved = 0

    for entry in items[:_DEEP_MAX_ITEMS]:
        if not isinstance(entry, dict) or pending.count_queue() >= pending.CAP:
            continue
        agent = entry.get("agent")
        if agent not in target_agents:
            continue
        item = {k: entry[k] for k in ("op", "rule", "summary", "text") if k in entry}
        summary = item.get("summary")
        if (agent, summary) in existing_summaries:
            continue
        try:
            built = proposal.build(item, agent, now=now)
            pending.write(built)
        except (ValueError, OSError):
            continue
        existing_summaries.add((agent, built["summary"]))
        saved += 1
        lines.append(f"저장: {built['id']} {built['summary']}")

    if saved == 0:
        return [f"AI 심화 분석 완료({backend}): 중복 없는 새 제안 없음 · 대기 {pending.count_queue()}건"]
    lines.append(f"AI 심화 분석 완료({backend}): {saved}건 생성 · 대기 {pending.count_queue()}건")
    return lines
