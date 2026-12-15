"""공용 스킬 저장소(`~/.clew/skills/`) 및 상황별 모드(`clew mode`) 전환 엔진.

정본은 `~/.clew/skills/<스킬명>/` 1곳에만 두고, `clew mode`가 현재 활성화된 모드의 스킬만
Claude · Codex · Antigravity 에이전트 폴더에 배포한다. 시스템 스킬 · 비-clew 사용자 스킬은 건드리지 않는다.
"""

import json
import os
import shutil
from pathlib import Path

from clew.core import adapters, lock, pack_store, paths, profile_repo
from clew.core.atomic import dedupe_paths, is_link, write_atomic

PROTECTED_SKILLS = frozenset({
    "evolve",
    "orca-cli",
    "orchestration",
    "orca-computer-use",
    "synced",
})

# 단일 정본 스키마(`clew/core/modes.json`)에서 기본 모드 배정표를 읽는다 (Rust clew-ui와 공유).
_MODES_SCHEMA = json.loads((Path(__file__).parent / "modes.json").read_text(encoding="utf-8-sig"))
DEFAULT_MODES: dict[str, tuple[str, ...]] = {
    entry["name"]: tuple(entry["skills"]) for entry in _MODES_SCHEMA["modes"]
}
_MODE_LABELS: dict[str, str] = {
    entry["name"]: entry["label"] for entry in _MODES_SCHEMA["modes"]
}


def load_modes() -> dict[str, tuple[str, ...]]:
    """기본 6개 모드와 `profile.json`의 사용자 정의 `modes`를 합쳐 돌려준다."""
    merged: dict[str, tuple[str, ...]] = dict(DEFAULT_MODES)
    try:
        profile = profile_repo.read_profile()
    except (OSError, ValueError):
        return merged
    custom = profile.get("modes")
    if isinstance(custom, dict):
        for name, items in custom.items():
            if isinstance(name, str) and name and name != "all" and isinstance(items, list):
                clean = tuple(x for x in items if isinstance(x, str) and x)
                merged[name] = clean
    return merged


def read_active_modes() -> list[str]:
    """현재 활성 모드 목록. 파일이 없으면 `['all']`."""
    state_path = paths.mode_state_file()
    if not state_path.is_file() or is_link(state_path):
        return ["all"]
    try:
        data = json.loads(state_path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return ["all"]
    active = data.get("active") if isinstance(data, dict) else None
    if isinstance(active, list) and all(isinstance(x, str) and x for x in active) and active:
        return active
    return ["all"]


def write_active_modes(active: list[str]) -> None:
    if is_link(paths.clew_dir()) or is_link(paths.mode_state_file()):
        raise OSError("~/.clew 또는 mode.json이 심볼릭 링크/정션이라 기록을 거부한다")
    paths.clew_dir().mkdir(parents=True, exist_ok=True)
    payload = (json.dumps({"v": 1, "active": active}, ensure_ascii=False) + "\n").encode("utf-8")
    write_atomic(paths.mode_state_file(), payload, backup=False)


def parse_mode_tokens(tokens: list[str], current: list[str], known: dict[str, tuple[str, ...]]) -> list[str]:
    """`core`, `core +design`, `+docs`, `-docs`, `all` 토큰을 최종 활성 모드 목록으로 해석한다."""
    if not tokens:
        raise ValueError("모드 이름을 지정한다")
    if tokens == ["all"]:
        return ["all"]

    first = tokens[0]
    if first.startswith(("+", "-")):
        # all 상태에서 -모드를 누르면 전체 목록에서 해당 모드만 제외한다.
        if current == ["all"] and first.startswith("-"):
            result = list(known.keys())
        else:
            result = ["core"] if current == ["all"] else list(current)
        rest = tokens
    else:
        if first not in known:
            raise ValueError(f"알 수 없는 모드: {first} (가능: {', '.join(known)}, all)")
        result = [first]
        rest = tokens[1:]

    for tok in rest:
        if tok == "all":
            return ["all"]
        if tok.startswith("+"):
            name = tok[1:]
            if name not in known:
                raise ValueError(f"알 수 없는 모드: {name} (가능: {', '.join(known)}, all)")
            if name not in result:
                result.append(name)
        elif tok.startswith("-"):
            name = tok[1:]
            if name not in known:
                raise ValueError(f"알 수 없는 모드: {name} (가능: {', '.join(known)}, all)")
            result = [m for m in result if m != name]
        else:
            if tok not in known:
                raise ValueError(f"알 수 없는 모드: {tok} (가능: {', '.join(known)}, all)")
            if tok not in result:
                result.append(tok)

    return result or ["core"]


def _copy_skill_tree(src: Path, dst: Path, mark: dict) -> None:
    """`src` 폴더를 원자적 임시 폴더 경유로 `dst`에 복사하고 `.clew-pack.json`을 기록한다."""
    files: list[Path] = []
    for current, names, found in os.walk(src):
        names[:] = [n for n in names if n != "__pycache__" and n.lower() != ".git" and not is_link(Path(current, n))]
        for fname in found:
            fpath = Path(current, fname)
            if fname == pack_store.MARK or is_link(fpath):
                continue
            files.append(fpath.relative_to(src))
    hashes = {rel.as_posix(): pack_store.sha256(src / rel) for rel in files}
    new_mark = dict(mark)
    new_mark["v"] = 1
    new_mark["files"] = hashes

    dst.parent.mkdir(parents=True, exist_ok=True)
    staging = dst.with_name(f".{dst.name}.clew-mode-new")
    if staging.exists():
        pack_store.remove_tree(staging)
    try:
        staging.mkdir(parents=True)
        (staging / pack_store.MARK).write_text(json.dumps(new_mark, ensure_ascii=False) + "\n", encoding="utf-8")
        for rel in files:
            (staging / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src / rel, staging / rel)
        if os.path.lexists(dst):
            if pack_store.is_pack(dst):
                old = dst.with_name(f".{dst.name}.clew-mode-old")
                if old.exists():
                    pack_store.remove_tree(old)
                pack_store.rename_retry(dst, old)
                try:
                    pack_store.rename_retry(staging, dst)
                except OSError:
                    pack_store.rename_retry(old, dst)
                    raise
                pack_store.remove_tree(old)
            else:
                raise ValueError(f"{dst}: clew 것이 아닌 폴더가 있어 덮어쓰지 않았다")
        else:
            pack_store.rename_retry(staging, dst)
    finally:
        if staging.exists():
            shutil.rmtree(staging, ignore_errors=True)


def _skill_roots_for_profile() -> list[Path]:
    agents = list(profile_repo.read_profile()["agents"])
    return dedupe_paths([adapters.skill_target(a).parent for a in agents])


def pool_skills() -> dict[str, Path]:
    """`~/.clew/skills/` 공용 풀에 있는 유효한 스킬 폴더 목록."""
    pool = paths.skills_pool_dir()
    if not pool.is_dir() or is_link(pool):
        return {}
    found: dict[str, Path] = {}
    for entry in sorted(pool.iterdir()):
        if entry.name.startswith(".") or not entry.is_dir() or is_link(entry):
            continue
        if (entry / "SKILL.md").is_file() and not is_link(entry / "SKILL.md"):
            found[entry.name] = entry
    return found


def collect_to_pool(*, include_synced: bool = False) -> dict[str, list[str]]:
    """에이전트 폴더에 설치된 clew 팩(및 선택적으로 `synced/` 디자인·오피스 스킬)을 `~/.clew/skills/` 공용 풀로 수집한다."""
    if is_link(paths.clew_dir()) or is_link(paths.skills_pool_dir()):
        raise OSError("공용 스킬 풀 또는 ~/.clew 경로가 심볼릭 링크/정션이라 수집을 거부한다")
    pool = paths.skills_pool_dir()
    pool.mkdir(parents=True, exist_ok=True)
    known_modes = load_modes()
    mode_skill_names = {s for skills in known_modes.values() for s in skills}

    collected: list[str] = []
    skipped: list[str] = []
    warnings: list[str] = []

    with lock.held():
        roots = _skill_roots_for_profile()
        # 1) 에이전트 폴더의 clew 관리 팩 수집
        for root in roots:
            if not root.is_dir() or is_link(root):
                continue
            for entry in sorted(root.iterdir()):
                if entry.name.startswith(".") or entry.name in PROTECTED_SKILLS or is_link(entry):
                    continue
                if not pack_store.is_pack(entry) or not (entry / "SKILL.md").is_file() or is_link(entry / "SKILL.md"):
                    continue
                dest = pool / entry.name
                mark = pack_store.read_mark(entry)
                if dest.exists() and pack_store.is_pack(dest):
                    dest_mark = pack_store.read_mark(dest)
                    if dest_mark.get("files") == mark.get("files") and dest_mark.get("commit") == mark.get("commit"):
                        continue
                _copy_skill_tree(entry, dest, mark)
                if entry.name not in collected:
                    collected.append(entry.name)

        # 2) 계정 동기화 폴더(`synced/<버킷>/`)에서 모드 배정 대상 스킬 수집 (원본 synced/는 절대 삭제하지 않음)
        if include_synced:
            for root in roots:
                synced_root = root / "synced"
                if not synced_root.is_dir() or is_link(synced_root):
                    continue
                for bucket in sorted(synced_root.iterdir()):
                    if not bucket.is_dir() or is_link(bucket) or bucket.name.startswith("."):
                        continue
                    for skill_dir in sorted(bucket.iterdir()):
                        name = skill_dir.name
                        if name.startswith(".") or name in PROTECTED_SKILLS:
                            continue
                        if name not in mode_skill_names:
                            continue
                        if not skill_dir.is_dir() or is_link(skill_dir):
                            continue
                        if not (skill_dir / "SKILL.md").is_file() or is_link(skill_dir / "SKILL.md"):
                            continue
                        dest = pool / name
                        if dest.exists():
                            skipped.append(name)
                            continue
                        mark = {
                            "v": 1,
                            "name": name,
                            "source": "synced",
                            "commit": None,
                            "license": "account-synced",
                        }
                        _copy_skill_tree(skill_dir, dest, mark)
                        if name not in collected:
                            collected.append(name)

    return {"collected": sorted(collected), "skipped": sorted(set(skipped)), "warnings": warnings}


def apply_modes(tokens: list[str]) -> dict:
    """모드 토큰을 해석해 `~/.clew/skills/` 공용 풀 기준으로 3대 에이전트 스킬을 켜고 끈다."""
    known = load_modes()
    current = read_active_modes()
    next_modes = parse_mode_tokens(tokens, current, known)

    if "all" in next_modes:
        wanted: set[str] | None = None  # 공용 풀 전체 활성
    else:
        wanted = set()
        for m in next_modes:
            wanted.update(known.get(m, ()))

    activated: list[str] = []
    deactivated: list[str] = []
    warnings: list[str] = []

    with lock.held():
        pool = pool_skills()
        roots = _skill_roots_for_profile()
        for name, src in pool.items():
            if name in PROTECTED_SKILLS:
                continue
            should_enable = wanted is None or name in wanted
            mark = pack_store.read_mark(src) if pack_store.is_pack(src) else {
                "v": 1, "name": name, "source": "local", "commit": None, "license": "MIT",
            }
            for root in roots:
                root.mkdir(parents=True, exist_ok=True)
                target = root / name
                if should_enable:
                    if os.path.lexists(target):
                        if not pack_store.is_pack(target):
                            warnings.append(f"{target}: 비-clew 폴더가 있어 건너뛰었다")
                            continue
                        tmark = pack_store.read_mark(target)
                        if pack_store.is_pristine(target) and tmark.get("files") == mark.get("files"):
                            continue
                    _copy_skill_tree(src, target, mark)
                    if name not in activated:
                        activated.append(name)
                else:
                    if os.path.lexists(target):
                        if not pack_store.is_pack(target):
                            warnings.append(f"{target}: 비-clew 폴더가 있어 끄지 않았다")
                            continue
                        pack_store.dispose_pack_folder(target, name, warnings)
                        if name not in deactivated:
                            deactivated.append(name)
        write_active_modes(next_modes)

    # P1-1: 모드 변경에 맞춰 3대 에이전트 관리 구간(온디맨드 스킬 배정표)을 자동 동기화한다.
    try:
        from clew.core import sync as clew_sync
        clew_sync.sync_all()
    except Exception as error:
        warnings.append(f"관리 구간 자동 sync 건너뜀: {error}")

    return {
        "active": next_modes,
        "activated": sorted(activated),
        "deactivated": sorted(deactivated),
        "warnings": warnings,
        "pool_count": len(pool),
    }


def is_skill_active_in_modes(skill_name: str) -> bool:
    """현재 활성 모드 기준으로 `skill_name`이 에이전트 폴더에 적재되어야 하는지 돌려준다."""
    active = read_active_modes()
    if "all" in active:
        return True
    known = load_modes()
    for mode_name in active:
        if skill_name in known.get(mode_name, ()):
            return True
    return False


def render_routing_table(compact: bool = False) -> str:
    """`all`이 아닌 경량 모드일 때, 꺼져 있는 도메인의 `~/.clew/skills/` 온디맨드 참조 배정표를 만든다."""
    active = read_active_modes()
    if "all" in active:
        return ""
    pool = set(pool_skills())
    if not pool:
        return ""
    known = load_modes()
    active_set = set(active)
    chunks: list[str] = []
    for name, skills in known.items():
        if name == "core" or name in active_set:
            continue
        present = [s for s in skills if s in pool]
        if not present:
            continue
        sample = ",".join(present[:2])
        suffix = f"({len(present)})" if len(present) > 2 else ""
        if compact:
            chunks.append(f"`{name}`:{sample}{suffix}")
        else:
            label = _MODE_LABELS.get(name, name)
            chunks.append(f"{label}[`{name}`:`{sample}`{suffix}]")
    if not chunks:
        return ""
    if compact:
        lines = ["- " + " | ".join(chunks[i:i + 4]) for i in range(0, len(chunks), 4)]
        header = (
            "## On-Demand Skills (`~/.clew/skills/`)\n"
            "- For matching domains, slice via `clew skill <name> --toc` then `--section <n>` (fallback: `SKILL.md` or `clew mode +<mode>`)."
        )
        return header + "\n" + "\n".join(lines)
    # 3개씩 한 줄로 묶어 15개 세부 모드도 ~160 tok 이내로 유지한다.
    lines = ["- " + " · ".join(chunks[i:i + 3]) for i in range(0, len(chunks), 3)]
    header = (
        "## 온디맨드 스킬 (`~/.clew/skills/`)\n"
        "- 해당 도메인 작업 시 `clew skill <이름> --toc` 후 `--section <번호>`로 필요한 절만 읽는다(차단 시 `clew mode +<모드>`)."
    )
    return header + "\n" + "\n".join(lines)


def status() -> dict:
    """현재 활성 모드, 공용 풀 수, 에이전트별 활성 스킬 수를 돌려준다."""
    known = load_modes()
    active = read_active_modes()
    pool = pool_skills()
    per_agent: dict[str, int] = {}
    for agent in profile_repo.read_profile()["agents"]:
        root = adapters.skill_target(agent).parent
        count = 0
        if root.is_dir() and not is_link(root):
            for entry in root.iterdir():
                if entry.name.startswith(".") or not entry.is_dir() or is_link(entry):
                    continue
                if (entry / "SKILL.md").is_file() and not is_link(entry / "SKILL.md"):
                    count += 1
        per_agent[agent] = count
    return {
        "active": active,
        "modes": {k: len(v) for k, v in known.items()},
        "pool_count": len(pool),
        "per_agent": per_agent,
    }
