"""외부 스킬 팩: 매니페스트 검사, commit SHA 고정 설치, 통째 백업 규칙으로 안전한 교체 · 제거."""

import contextlib
import json
import os
import re
import shutil
import tempfile
from pathlib import Path
from typing import NamedTuple

from clew.core import adapters, guard, lock, pack_store, paths, profile_repo
from clew.core.atomic import dedupe_paths, is_link
from clew.core.pack_store import MARK, MAX_BYTES, MAX_FILES, PackError
from clew.core.paths import AGENTS

GIT_TIMEOUT = 120
_NAME = re.compile(r"[a-z0-9][a-z0-9-]{0,39}")
_SHA = re.compile(r"[0-9a-f]{40}")
_GITHUB_SPEC = re.compile(r"[A-Za-z0-9._-]+/[A-Za-z0-9._-]+")

# 기존 호출처 · 시험 호환용 별칭 (정본은 clew/core/pack_store.py).
_is_pack = pack_store.is_pack
_read_mark = pack_store.read_mark
_remove_tree = pack_store.remove_tree
_remove_pristine_tree = pack_store.remove_pristine_tree
_sha256 = pack_store.sha256
_mark_files = pack_store.mark_files
_is_pristine = pack_store.is_pristine
_rename_into = pack_store.rename_into
_backup_folder = pack_store.backup_folder
_recover_interrupted = pack_store.recover_interrupted


def _dispose_pack_folder(folder: Path, label: str, warnings: list[str]) -> None:
    pack_store.dispose_pack_folder(folder, label, warnings, backup_fn=_backup_folder)


def _source_files(repo: Path, origin: Path) -> tuple[Path, list[Path]]:
    return pack_store.source_files(repo, origin, max_files=MAX_FILES, max_bytes=MAX_BYTES)


def _replace_folder(
    pack: dict, source: Path, files: list[Path], new_hashes: dict[str, str], target: Path, warnings: list[str]
) -> None:
    pack_store.replace_folder(pack, source, files, new_hashes, target, warnings, backup_fn=_backup_folder)


class InstallResult(NamedTuple):
    installed: list[Path]
    warnings: list[str]
    up_to_date: list[Path]


def manifest_path() -> Path:
    return adapters.packs_root() / "manifest.json"


@contextlib.contextmanager
def _pack_lock():
    paths.clew_dir().mkdir(parents=True, exist_ok=True)
    with lock.held():
        yield


# --- 매니페스트 ------------------------------------------------------------------


def _line(value: object, limit: int) -> bool:
    # 미리보기에 그대로 보인다. `isprintable`이 개행 · 제어 · 방향 제어 문자를 막는다.
    return isinstance(value, str) and 0 < len(value) <= limit and value.isprintable()


def _relative(value: object) -> bool:
    return (_line(value, 200) and "\\" not in value and ":" not in value
            and not value.startswith("/") and ".." not in value.split("/"))


def _problem(pack: object, schemes: tuple[str, ...]) -> str | None:
    """틀린 필드 이름. 맞으면 None."""
    if not isinstance(pack, dict):
        return "항목"
    name, source, agents = pack.get("name"), pack.get("source"), pack.get("agents")
    if not isinstance(name, str) or not _NAME.fullmatch(name) or name == "evolve":
        return "name"
    if pack.get("kind") != "skill":
        return "kind"
    if not _line(pack.get("description"), 200):
        return "description"
    if source == "local":
        if "commit" in pack or "path" in pack:
            return "commit · path (local에는 없어야 한다)"
    else:
        if not _line(source, 500) or not source.startswith(schemes):
            return "source"
        commit = pack.get("commit")
        if not isinstance(commit, str) or not _SHA.fullmatch(commit):
            return "commit"
        if "path" in pack and not _relative(pack["path"]):
            return "path"
    if not _line(pack.get("license"), 64):
        return "license"
    if not isinstance(agents, list) or not agents or any(agent not in AGENTS for agent in agents):
        return "agents"
    return None


def load_manifest(path: Path | None = None, allow_file: bool = False) -> list[dict]:
    """하나라도 틀리면 매니페스트 전체를 거부한다. `allow_file`(`file://` 출처)은 시험만 쓴다."""
    schemes = ("https://", "file://") if allow_file else ("https://",)
    path = path or manifest_path()
    try:
        data = json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError, RecursionError) as error:
        raise PackError(f"{path}을 읽지 못했다: {error}") from None
    if not (isinstance(data, dict) and type(data.get("v")) is int and data["v"] == 1
            and isinstance(data.get("packs"), list)):
        raise PackError(f'{path}: 최상위는 {{"v": 1, "packs": [...]}}여야 한다')
    names = set()
    for number, pack in enumerate(data["packs"], 1):
        problem = _problem(pack, schemes)
        if problem is None and pack["name"] in names:
            problem = "name (겹친다)"
        if problem:
            raise PackError(f"{path}: {number}번째 팩의 {problem}이 틀렸다")
        names.add(pack["name"])
    return data["packs"]


# --- 외부 GitHub 저장소 ------------------------------------------------------------


def github_url(owner: str, repo: str) -> str:
    """외부 GitHub 저장소 URL. 항상 `https://github.com/`으로 고정한다."""
    return f"https://github.com/{owner}/{repo}.git"


def parse_github_spec(spec: str, subpath: str | None = None) -> tuple[str, str, str]:
    """`<owner/repo>` 형식 검증 후 `(owner, repo, name)`을 돌려준다."""
    if not _line(spec, 200) or not _GITHUB_SPEC.fullmatch(spec):
        raise PackError(f"GitHub 저장소 형식(<owner/repo>)이 아니다: {spec}")
    owner, repo = spec.split("/", 1)
    if (".." in owner or ".." in repo
            or owner in (".", "..") or repo in (".", "..")
            or owner.startswith("-") or repo.startswith("-")):
        raise PackError(f"GitHub 저장소 이름이 규칙에 맞지 않는다: {spec}")
    if subpath is not None:
        if not _relative(subpath) or not subpath.strip("/"):
            raise PackError(f"path가 규칙에 맞지 않는다: {subpath}")
        raw_name = subpath.strip("/").split("/")[-1].lower()
    else:
        raw_name = repo.lower()
    if not _NAME.fullmatch(raw_name) or raw_name == "evolve":
        raise PackError(f"팩 이름이 규칙에 맞지 않는다: {raw_name}")
    return owner, repo, raw_name


def resolve_remote_head(url: str) -> str:
    """원격 저장소 기본 브랜치(HEAD)의 40자리 commit SHA를 조회한다."""
    try:
        output = profile_repo.git_at(
            Path(tempfile.gettempdir()), "ls-remote", "--", url, "HEAD", timeout=GIT_TIMEOUT,
        )
    except profile_repo.GitError as error:
        raise PackError(f"{url}: 원격 HEAD를 조회하지 못했다. {error}") from None
    for line in output.splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[1] == "HEAD" and _SHA.fullmatch(parts[0]):
            return parts[0]
    raise PackError(f"{url}: 원격 HEAD 커밋 SHA를 찾지 못했다")


def resolve_github_pack(spec: str, subpath: str | None = None, *, allow_file: bool = False) -> dict:
    """매니페스트 밖 외부 GitHub 저장소의 HEAD SHA를 조회해 합성 pack dict를 만든다.

    `allow_file`(`file://` 출처)은 시험만 쓴다."""
    owner, repo, name = parse_github_spec(spec, subpath)
    url = github_url(owner, repo)
    schemes = ("https://", "file://") if allow_file else ("https://",)
    if not _line(url, 500) or not url.startswith(schemes):
        raise PackError(f"허용되지 않은 출처 URL이다: {url}")
    agents = list(profile_repo.read_profile()["agents"])
    commit = resolve_remote_head(url)
    clean_path = subpath.strip("/") if subpath is not None else None
    description = f"외부 GitHub 저장소 ({owner}/{repo}" + (f", path={clean_path})" if clean_path else ")")
    pack: dict = {
        "name": name,
        "kind": "skill",
        "description": description,
        "source": url,
        "commit": commit,
        "license": "unknown (외부 GitHub)",
        "agents": agents,
    }
    if clean_path is not None:
        pack["path"] = clean_path
    if agents:
        problem = _problem(pack, schemes)
        if problem:
            raise PackError(f"외부 팩 {problem}이 규칙에 맞지 않는다")
    return pack


# --- 대상 폴더 --------------------------------------------------------------------


def targets(pack: dict) -> list[Path]:
    """profile의 에이전트 ∩ 팩의 에이전트마다 1곳. 정션으로 같은 실제 폴더를 공유하면 1번만 포함한다."""
    agents = [a for a in profile_repo.read_profile()["agents"] if a in pack["agents"]]
    return dedupe_paths([adapters.skill_target(a).parent / pack["name"] for a in agents])


def _skill_roots() -> list[Path]:
    return dedupe_paths([adapters.skill_target(a).parent for a in AGENTS])


def state(pack: dict, folder: Path) -> str:
    """"설치됨" | "없음" | "다른 커밋" | "비-clew 폴더"."""
    if not os.path.lexists(folder):
        return "없음"
    if not pack_store.is_pack(folder):
        return "비-clew 폴더"
    mark = pack_store.read_mark(folder)
    same = mark.get("name") == pack["name"] and mark.get("commit") == pack.get("commit")
    return "설치됨" if same else "다른 커밋"


# --- 원격 다운로드 · 스테이징 -------------------------------------------------------


def _download(pack: dict, temp: Path) -> Path:
    """`commit`을 체크아웃한 저장소 폴더."""
    repo = temp / "repo"
    repo.mkdir()
    options = ("-c", "core.symlinks=false")
    try:
        profile_repo.git_at(repo, *options, "init", "-q", timeout=GIT_TIMEOUT)
        profile_repo.git_at(repo, "remote", "add", "origin", pack["source"], timeout=GIT_TIMEOUT)
        profile_repo.git_at(
            repo, *options, "fetch", "--quiet", "--depth", "1", "--filter=blob:none",
            "--no-tags", "origin", pack["commit"], timeout=GIT_TIMEOUT,
        )
        if pack.get("path"):
            pattern = f"/{pack['path'].strip('/')}/"
            profile_repo.git_at(repo, "sparse-checkout", "init", "--no-cone", timeout=GIT_TIMEOUT)
            profile_repo.git_at(repo, "sparse-checkout", "set", "--", pattern, timeout=GIT_TIMEOUT)
        profile_repo.git_at(repo, *options, "checkout", "--quiet", "--detach", "FETCH_HEAD",
                            timeout=GIT_TIMEOUT)
        head = profile_repo.git_at(repo, "rev-parse", "HEAD").strip()
    except profile_repo.GitError as error:
        raise PackError(f"{pack['name']}: 내려받지 못했다. {error}") from None
    if head != pack["commit"]:
        raise PackError(f"{pack['name']}: 받은 커밋 {head}이 매니페스트의 {pack['commit']}와 다르다")
    return repo


class Staged(NamedTuple):
    """임시 폴더에 내려받아 검증한 팩 본문."""
    source: Path
    files: list[Path]
    hashes: dict[str, str]


def _discover_bundle_skills(repo: Path, origin: Path) -> list[tuple[str, Path]]:
    """루트에 `SKILL.md`가 없는 외부 플러그인 저장소에서 `skills/<이름>/SKILL.md` 묶음을 찾는다."""
    repo_root = repo.resolve()
    folder = origin.resolve()
    if not folder.is_relative_to(repo_root) or not folder.is_dir():
        return []
    candidates: list[Path] = []
    skills_dir = folder / "skills"
    if skills_dir.is_dir() and not is_link(skills_dir) and skills_dir.resolve().is_relative_to(repo_root):
        candidates.append(skills_dir)
    elif folder.name == "skills":
        candidates.append(folder)
    found: list[tuple[str, Path]] = []
    seen: set[str] = set()
    for parent in candidates:
        for child in sorted(parent.iterdir()):
            if not child.is_dir() or is_link(child):
                continue
            name = child.name.lower()
            if not _NAME.fullmatch(name) or name == "evolve" or name in seen:
                continue
            skill_md = child / "SKILL.md"
            if skill_md.is_file() and not is_link(skill_md):
                seen.add(name)
                found.append((name, child))
    return found


@contextlib.contextmanager
def stage_pack_bundle(pack: dict, warnings: list[str]):
    """단일 팩 또는 외부 플러그인의 `skills/*` 묶음을 1회 내려받아 `(pack, Staged)` 목록을 준다."""
    temp = Path(tempfile.mkdtemp(prefix="clew-pack-"))
    try:
        if pack["source"] == "local":
            repo = adapters.packs_root()
            origin = repo / pack["name"]
        else:
            repo = _download(pack, temp)
            origin = repo / pack.get("path", "")
        origin_resolved = origin.resolve()
        if (origin_resolved.is_relative_to(repo.resolve())
                and origin_resolved.is_dir()
                and (origin_resolved / "SKILL.md").is_file()
                and not is_link(origin_resolved / "SKILL.md")):
            source, files = _source_files(repo, origin)
            hashes = {rel.as_posix(): _sha256(source / rel) for rel in files if rel != Path(MARK)}
            yield [(pack, Staged(source, files, hashes))]
            return
        discovered = _discover_bundle_skills(repo, origin)
        if not discovered:
            raise PackError("원본 폴더에 SKILL.md가 없다")
        staged_items: list[tuple[dict, Staged]] = []
        for skill_name, skill_dir in discovered:
            source, files = _source_files(repo, skill_dir)
            hashes = {rel.as_posix(): _sha256(source / rel) for rel in files if rel != Path(MARK)}
            sub_pack = {
                **pack,
                "name": skill_name,
                "path": source.relative_to(repo.resolve()).as_posix(),
                "bundle": pack["name"],
            }
            if pack.get("path"):
                sub_pack["bundle_path"] = pack["path"]
            staged_items.append((sub_pack, Staged(source, files, hashes)))
        yield staged_items
    finally:
        try:
            _remove_tree(temp)
        except OSError as error:
            warnings.append(f"{temp}: 임시 폴더를 지우지 못했다: {error}")


@contextlib.contextmanager
def stage_pack(pack: dict, warnings: list[str]):
    """`commit`을 임시 폴더로 내려받아 검증한 본문을 준다. 끝나면(거부 · 오류 포함) 임시 폴더를 지운다."""
    temp = Path(tempfile.mkdtemp(prefix="clew-pack-"))
    try:
        if pack["source"] == "local":
            repo = adapters.packs_root()
            origin = repo / pack["name"]
        else:
            repo = _download(pack, temp)
            origin = repo / pack.get("path", "")
        source, files = _source_files(repo, origin)
        yield Staged(source, files, {rel.as_posix(): _sha256(source / rel) for rel in files if rel != Path(MARK)})
    finally:
        try:
            _remove_tree(temp)
        except OSError as error:
            warnings.append(f"{temp}: 임시 폴더를 지우지 못했다: {error}")


PREVIEW_LINES = 20
PREVIEW_CHARS = 1200
PREVIEW_FILES = 20
PREVIEW_FINDINGS = 5
_EXEC_EXTS = frozenset({".py", ".sh", ".ps1", ".cmd", ".bat", ".js", ".ts", ".exe"})


def _printable(text: str) -> str:
    # 확인 창 · 터미널에 그대로 보인다. 제어 · 방향 제어 문자로 미리보기를 위장하지 못하게 한다.
    return "".join(ch if ch.isprintable() else "?" for ch in text)


def _strip_frontmatter(text: str) -> str:
    """앞쪽 YAML frontmatter(`--- ... ---`)를 건너뛴 본문을 돌려준다. 본문이 비면 원문을 돌려준다."""
    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        return text
    for index in range(1, len(lines)):
        if lines[index].strip() in ("---", "..."):
            body = "\n".join(lines[index + 1:]).lstrip("\n")
            return body if body.strip() else text
    return text


def stage_summary(stage: Staged) -> list[str]:
    """사람이 승인 전에 볼 요약: 파일 목록 · 실행 파일 수 · 스테이징 경로 · `SKILL.md` 본문 · `guard.scan` 경고."""
    ordered = sorted(stage.files, key=lambda rel: rel.as_posix())
    sizes = [(rel, (stage.source / rel).stat().st_size) for rel in ordered]
    size = sum(item_size for _, item_size in sizes)
    exec_count = sum(1 for rel, _ in sizes if rel.suffix.lower() in _EXEC_EXTS)
    findings = []
    for rel, _ in sizes:
        text = (stage.source / rel).read_bytes().decode("utf-8", "replace")
        findings += [f"{rel.as_posix()}:{f.line} {f.kind}" for f in guard.scan(text)]
    file_lines = [
        f"  - {_printable(rel.as_posix())} ({item_size} B)"
        for rel, item_size in sizes[:PREVIEW_FILES]
    ]
    if len(sizes) > PREVIEW_FILES:
        file_lines.append(f"  - 외 {len(sizes) - PREVIEW_FILES}개")
    skill_raw = (stage.source / "SKILL.md").read_bytes().decode("utf-8", "replace")
    skill_body = _strip_frontmatter(skill_raw)[:PREVIEW_CHARS]
    preview = [f"  | {_printable(line)}" for line in skill_body.splitlines()[:PREVIEW_LINES]]
    lines = [
        f"파일: {len(sizes)}개 · {size} 바이트 (실행 파일 {exec_count}개)",
        *file_lines,
        f"스테이징 경로: {_printable(str(stage.source))}",
        "SKILL.md 미리보기:",
        *preview,
        f"guard.scan 경고: {len(findings)}건",
    ]
    lines += [f"  - {_printable(item)}" for item in findings[:PREVIEW_FINDINGS]]
    if len(findings) > PREVIEW_FINDINGS:
        lines.append(f"  - 외 {len(findings) - PREVIEW_FINDINGS}건")
    return lines


def install(pack: dict, warnings: list[str] | None = None, stage: Staged | None = None) -> InstallResult:
    """(설치한 폴더, 경고, 이미 최신이라 건너뛴 폴더). 실패는 PackError · OSError · lock.Busy.

    `stage`를 주면 다시 내려받지 않고 사람이 본 그 본문을 설치한다."""
    installed: list[Path] = []
    up_to_date: list[Path] = []
    notes = warnings if warnings is not None else []
    with _pack_lock():
        usable = []
        for target in targets(pack):
            _recover_interrupted(target, notes)
            if state(pack, target) == "비-clew 폴더":
                notes.append(f"{target}: clew 것이 아닌 같은 이름의 폴더가 있어 건너뛰었다")
            else:
                usable.append(target)
        if not usable:
            if not notes:
                notes.append(f"{pack['name']}: 설치할 에이전트가 profile에 없다")
            return InstallResult(installed, notes, up_to_date)
        with contextlib.nullcontext(stage) if stage is not None else stage_pack(pack, notes) as current:
            source, files, new_hashes = current
            deploy_to_agents = True
            try:
                from clew.core import modes as clew_modes
                deploy_to_agents = clew_modes.is_skill_active_in_modes(pack["name"])
            except Exception:
                deploy_to_agents = True
            if deploy_to_agents:
                for target in usable:
                    mark = _read_mark(target) if _is_pack(target) else {}
                    if (_is_pristine(target) and mark.get("name") == pack["name"]
                            and mark.get("commit") == pack.get("commit") and mark.get("files") == new_hashes):
                        notes.append(f"{target}: 이미 최신이라 건너뛰었다")
                        up_to_date.append(target)
                        continue
                    _replace_folder(pack, source, files, new_hashes, target, notes)
                    installed.append(target)
                if installed or up_to_date:
                    _sync_pool_copy(pack, source, files, new_hashes, notes)
            else:
                pool_target = paths.skills_pool_dir() / pack["name"]
                _sync_pool_copy(pack, source, files, new_hashes, notes)
                installed.append(pool_target)
                notes.append(f"{pack['name']}: 현재 경량 모드 비활성 대상이라 공용 풀에만 반영했다")
    return InstallResult(installed, notes, up_to_date)


def _sync_pool_copy(
    pack: dict, source: Path, files: list[Path], new_hashes: dict[str, str], notes: list[str]
) -> None:
    """설치 · 갱신한 팩을 `~/.clew/skills/<이름>` 공용 풀에도 동기화한다."""
    pool_root = paths.skills_pool_dir()
    if is_link(pool_root):
        return
    pool_target = pool_root / pack["name"]
    if os.path.lexists(pool_target):
        if not _is_pack(pool_target):
            return
        mark = _read_mark(pool_target)
        if (_is_pristine(pool_target) and mark.get("name") == pack["name"]
                and mark.get("commit") == pack.get("commit") and mark.get("files") == new_hashes):
            return
    _replace_folder(pack, source, files, new_hashes, pool_target, notes)


def _pool_folders_for(name: str) -> list[Path]:
    if not _NAME.fullmatch(name):
        return []
    pool_root = paths.skills_pool_dir()
    if not pool_root.is_dir() or is_link(pool_root):
        return []
    matched: list[Path] = []
    for entry in sorted(pool_root.iterdir()):
        if not _is_pack(entry):
            continue
        mark = _read_mark(entry)
        if mark.get("name") == name or mark.get("bundle") == name:
            matched.append(entry)
    return matched


def install_bundle(pack: dict, warnings: list[str] | None = None) -> InstallResult:
    """단일 팩 또는 `skills/*` 멀티스킬 번들 팩을 1회 스테이징해 설치한다."""
    notes = warnings if warnings is not None else []
    installed: list[Path] = []
    up_to_date: list[Path] = []
    with _pack_lock():
        for target in targets(pack):
            _recover_interrupted(target, notes)
    with stage_pack_bundle(pack, notes) as items:
        for sub_pack, sub_stage in items:
            res = install(sub_pack, notes, sub_stage)
            installed.extend(res.installed)
            up_to_date.extend(res.up_to_date)
    return InstallResult(installed, notes, up_to_date)


def pack_summary_state(pack: dict) -> str:
    """목록 출력용 상태: 단일 팩은 `targets(pack)` 기준, 번들/비활성 팩은 에이전트 및 공용 풀 기준."""
    states = {state(pack, folder) for folder in targets(pack)} or {"없음"}
    if states == {"없음"}:
        bundle_folders = [f for f in installed_folders(pack["name"]) if _read_mark(f).get("bundle") == pack["name"]]
        if bundle_folders:
            commits = {_read_mark(f).get("commit") for f in bundle_folders}
            return "설치됨" if commits == {pack.get("commit")} else "다른 커밋"
        pool_entries = _pool_folders_for(pack["name"])
        if pool_entries:
            commits = {_read_mark(f).get("commit") for f in pool_entries}
            return "설치됨 (풀)" if commits == {pack.get("commit")} else "다른 커밋 (풀)"
    return states.pop() if len(states) == 1 else "일부"


def installed_external_packs() -> list[dict]:
    """설치된 외부 원격 팩(`source != "local"`)을 번들 단위로 중복 제거해 돌려준다 (공용 스킬 풀 포함)."""
    folders, _ = all_installed_folders()
    pool = paths.skills_pool_dir()
    if pool.is_dir() and not is_link(pool):
        try:
            folders = dedupe_paths(folders + [f for f in sorted(pool.iterdir()) if _is_pack(f)])
        except OSError:
            pass
    grouped: dict[str, dict] = {}
    for folder in folders:
        if folder.name.startswith("."):
            continue
        mark = _read_mark(folder)
        source = mark.get("source")
        if not isinstance(source, str) or not source or source in ("local", "synced"):
            continue
        if not source.startswith(("https://", "http://", "file://", "git@")):
            continue
        bundle_name = mark.get("bundle")
        key = bundle_name if isinstance(bundle_name, str) and bundle_name else mark.get("name")
        if not isinstance(key, str) or not key:
            continue
        if key not in grouped:
            path_val = mark.get("bundle_path") if bundle_name else mark.get("path")
            grouped[key] = {
                "name": key,
                "source": source,
                "commit": mark.get("commit") if isinstance(mark.get("commit"), str) else "",
                "path": path_val if isinstance(path_val, str) and path_val else None,
                "bundle": bool(bundle_name),
                "license": mark.get("license") if isinstance(mark.get("license"), str) else "unknown (외부 GitHub)",
                "folders": [],
            }
        grouped[key]["folders"].append(folder)
    return [grouped[k] for k in sorted(grouped)]


def check_updates(names: list[str] | None = None) -> list[dict]:
    """설치된 외부 팩의 원격 HEAD 커밋을 조회해 현재 커밋과 비교한다."""
    installed = installed_external_packs()
    if names is not None:
        wanted = set(names)
        installed = [item for item in installed if item["name"] in wanted]
    head_cache: dict[str, tuple[str | None, str | None]] = {}
    results: list[dict] = []
    for item in installed:
        url = item["source"]
        if url not in head_cache:
            try:
                head_cache[url] = (resolve_remote_head(url), None)
            except PackError as error:
                head_cache[url] = (None, str(error))
        latest, err = head_cache[url]
        current = item["commit"]
        if err is not None or latest is None:
            status = "확인 실패"
        elif latest == current:
            status = "최신"
        else:
            status = "업데이트 있음"
        results.append({
            "name": item["name"],
            "source": url,
            "current": current,
            "latest": latest or "",
            "status": status,
            "error": err or "",
            "path": item["path"],
            "bundle": item["bundle"],
            "license": item["license"],
        })
    return results


# --- 제거 -------------------------------------------------------------------------


def installed_folders(name: str) -> list[Path]:
    """`name` 팩의 표시 파일이 있는 폴더(중단된 삭제 잔여 폴더 포함). 매니페스트에서 빠진 팩도 찾는다."""
    if not _NAME.fullmatch(name):  # 명령 인자다. `..`로 스킬 폴더 밖을 가리키지 못하게 한다.
        return []
    prefix = f".{name}.clew-rm-"
    folders: list[Path] = []
    for root in _skill_roots():
        folders.append(root / name)
        if root.is_dir():
            folders += [f for f in sorted(root.iterdir()) if f.name.startswith(prefix)]
    matched: list[Path] = []
    for f in folders:
        if not _is_pack(f):
            continue
        mark = _read_mark(f)
        # 표식 JSON이 깨져 비어 있어도 폴더명이 일치하면 안전 백업 대상으로 포함한다.
        if mark.get("name") == name or mark.get("bundle") == name or not mark:
            matched.append(f)
    # 번들 이름으로 설치된 하위 스킬 폴더(예: ponytail-review)도 함께 찾는다.
    for root in _skill_roots():
        if not root.is_dir():
            continue
        for entry in sorted(root.iterdir()):
            if not _is_pack(entry):
                continue
            mark = _read_mark(entry)
            if mark.get("bundle") == name:
                matched.append(entry)
    return dedupe_paths(matched)


def all_installed_folders() -> tuple[list[Path], list[str]]:
    """모든 에이전트 스킬 폴더에서 `.clew-pack.json`이 있는 폴더와 읽기 오류 (실제 경로 중복 제거)."""
    found: list[Path] = []
    errors: list[str] = []
    for root in _skill_roots():
        try:
            if root.is_dir():
                found += [f for f in sorted(root.iterdir()) if _is_pack(f)]
        except OSError as error:
            errors.append(f"{root}: {error}")
    return dedupe_paths(found), errors


def remove(name: str, warnings: list[str] | None = None) -> list[Path]:
    folders = installed_folders(name)
    pool_entries = _pool_folders_for(name)
    if not folders and not pool_entries:
        return []
    notes = warnings if warnings is not None else []
    removed: list[Path] = []
    with _pack_lock():
        for folder in installed_folders(name):
            _dispose_pack_folder(folder, folder.name, notes)
            removed.append(folder)
        pool_removed: list[Path] = []
        for entry in _pool_folders_for(name):
            _dispose_pack_folder(entry, entry.name, notes)
            pool_removed.append(entry)
    return removed or pool_removed


def removable_folders(name: str) -> list[Path]:
    """`clew packs remove <이름>`으로 삭제 대상이 되는 에이전트 폴더와 공용 풀 폴더 목록."""
    return dedupe_paths(installed_folders(name) + _pool_folders_for(name))


def remove_all(warnings: list[str] | None = None) -> list[Path]:
    """`uninstall`용. 표시 파일이 있는 에이전트·공용 풀 폴더 전부와 `mode.json`을 정리한다."""
    candidates, errors = all_installed_folders()
    pool_candidates: list[Path] = []
    pool_root = paths.skills_pool_dir()
    if pool_root.is_dir() and not is_link(pool_root):
        try:
            pool_candidates = [f for f in sorted(pool_root.iterdir()) if _is_pack(f)]
        except OSError as error:
            errors.append(f"{pool_root}: {error}")
    removed: list[Path] = []
    pool_removed: list[Path] = []
    notes = warnings if warnings is not None else []
    if candidates or pool_candidates:
        with _pack_lock():
            for folder in candidates:
                try:
                    _dispose_pack_folder(folder, folder.name, notes)
                    removed.append(folder)
                except OSError as error:
                    errors.append(f"{folder}: {error}")
            for folder in pool_candidates:
                try:
                    _dispose_pack_folder(folder, folder.name, notes)
                    pool_removed.append(folder)
                except OSError as error:
                    errors.append(f"{folder}: {error}")
    mode_file = paths.mode_state_file()
    if mode_file.is_file() and not is_link(mode_file):
        try:
            mode_file.unlink()
        except OSError as error:
            errors.append(f"{mode_file}: {error}")
    if errors:
        raise PackError("팩을 지우지 못했다: " + " / ".join(errors))
    return removed or pool_removed
