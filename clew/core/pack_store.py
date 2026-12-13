"""스킬 팩 로컬 저장소: `.clew-pack.json` 표식, SHA-256 무결성 검증, 원자적 교체 및 통째 백업."""

import errno
import hashlib
import json
import os
import shutil
import stat
import time
from datetime import datetime, timezone
from pathlib import Path

from clew.core import paths
from clew.core.atomic import is_link

MARK = ".clew-pack.json"
MAX_FILES = 500
MAX_BYTES = 5 * 1024 * 1024


class PackError(ValueError):
    """매니페스트 · 출처가 규칙에 맞지 않거나 내려받지 못했다."""


def is_pack(folder: Path) -> bool:
    """링크 폴더가 아닌 유효한 clew 팩 폴더(`.clew-pack.json` 보유)인가."""
    return not is_link(folder) and (folder / MARK).is_file() and not is_link(folder / MARK)


def read_mark(folder: Path) -> dict:
    try:
        data = json.loads((folder / MARK).read_text(encoding="utf-8-sig"))
    except (OSError, ValueError, RecursionError):
        return {}
    return data if isinstance(data, dict) else {}


def _writable_and_retry(function, path, _) -> None:
    mode = stat.S_IRUSR | stat.S_IWUSR | (stat.S_IXUSR if os.path.isdir(path) else 0)
    os.chmod(path, mode)
    function(path)


def remove_tree(folder: Path) -> None:
    shutil.rmtree(folder, onerror=_writable_and_retry)


def _unlink_writable(path: Path) -> None:
    try:
        os.unlink(path)
    except OSError:
        os.chmod(path, stat.S_IRUSR | stat.S_IWUSR)
        os.unlink(path)


def remove_pristine_tree(folder: Path) -> None:
    """표식(`.clew-pack.json`)을 마지막에 지운다. 중간에 실패해도 재실행이 잔여 폴더를 찾을 수 있다."""
    mark = folder / MARK
    for entry in sorted(folder.iterdir()):
        if entry == mark:
            continue
        if entry.is_dir() and not is_link(entry):
            remove_tree(entry)
        else:
            _unlink_writable(entry)
    if os.path.lexists(mark):
        _unlink_writable(mark)
    folder.rmdir()


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def mark_files(mark: dict) -> dict[str, str] | None:
    files = mark.get("files")
    if isinstance(files, dict) and all(isinstance(k, str) and isinstance(v, str) for k, v in files.items()):
        return files
    return None


def is_pristine(folder: Path) -> bool:
    """폴더가 설치한 그대로(유효한 표식 해시와 실제 파일 목록이 대소문자 포함 일치, 링크 · 정션 없음)인가."""
    if not is_pack(folder):
        return False
    mark = read_mark(folder)
    if type(mark.get("v")) is not int or mark["v"] != 1 or not isinstance(mark.get("name"), str):
        return False
    recorded = mark_files(mark)
    if recorded is None:
        return False
    recorded_dirs: set[str] = set()
    for key in recorded:
        parent = Path(key).parent
        while parent != Path("."):
            recorded_dirs.add(parent.as_posix())
            parent = parent.parent
    scanned: dict[str, Path] = {}
    for current, names, found in os.walk(folder):
        for name in names:
            sub = Path(current, name)
            if is_link(sub):
                return False
            rel_dir = sub.relative_to(folder)
            if "__pycache__" in rel_dir.parts:
                continue
            if rel_dir.as_posix() not in recorded_dirs:
                return False
        for name in found:
            path = Path(current, name)
            if is_link(path):
                return False
            rel = path.relative_to(folder)
            if rel == Path(MARK) or "__pycache__" in rel.parts:
                continue
            scanned[rel.as_posix()] = path
    if set(scanned) != set(recorded):
        return False
    for key, path in scanned.items():
        if sha256(path) != recorded[key]:
            return False
    return True


def rename_into(folder: Path, root: Path, label: str) -> Path:
    """폴더를 `root` 아래 겹치지 않는 이름으로 `os.rename`한다."""
    root.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    base = f"{label}-{stamp}"
    dest = root / base
    seq = 1
    while os.path.lexists(dest):
        dest = root / f"{base}-{seq}"
        seq += 1
    os.rename(folder, dest)
    return dest


def backup_folder(folder: Path, label: str) -> Path:
    """폴더를 통째 `~/.clew/backup/packs/`로 `os.rename`한다. 복사 후 삭제하지 않는다."""
    try:
        return rename_into(folder, paths.pack_backup_dir(), label)
    except OSError as error:
        if error.errno != errno.EXDEV:
            raise
    return rename_into(folder, Path(os.path.realpath(folder)).parent.parent / "clew-pack-backup", label)


def rename_retry(src: Path, dst: Path) -> None:
    """Windows에서 방금 만든 폴더를 즉시 rename할 때 생기는 일시적 WinError 5를 짧게 재시도한다."""
    for attempt in range(6):
        try:
            os.rename(src, dst)
            return
        except PermissionError:
            if os.name != "nt" or attempt == 5:
                raise
            time.sleep(0.03 * (attempt + 1))


def dispose_pack_folder(folder: Path, label: str, warnings: list[str], *, backup_fn=None) -> None:
    """설치한 그대로이면 삭제하고, 아니면 `~/.clew/backup/packs/`로 통째 이동한다."""
    if is_pristine(folder):
        staging = rename_into(folder, folder.parent, f".{folder.name}.clew-rm")
        remove_pristine_tree(staging)
        return
    dest = (backup_fn or backup_folder)(folder, label)
    warnings.append(f"{folder}: 사용자가 추가 · 수정했거나 판정할 수 없는 파일이 있어 백업으로 옮겼다: {dest}")


def recover_interrupted(target: Path, warnings: list[str]) -> None:
    """다운로드 전에 직전 교체 중단 잔여물(`.clew-old`, `.clew-new`)을 복구 · 정리한다."""
    old = target.with_name(target.name + ".clew-old")
    new = target.with_name(target.name + ".clew-new")
    if os.path.lexists(old):
        if is_link(old):
            raise PackError(f"링크인 잔여 폴더가 있다: {old}")
        if not os.path.lexists(target):
            os.rename(old, target)
        else:
            dispose_pack_folder(old, f"{target.name}-old", warnings)
    if os.path.lexists(new):
        if is_link(new):
            raise PackError(f"링크인 잔여 폴더가 있다: {new}")
        dispose_pack_folder(new, f"{target.name}-new", warnings)


def source_files(
    repo: Path, origin: Path, *, max_files: int = MAX_FILES, max_bytes: int = MAX_BYTES
) -> tuple[Path, list[Path]]:
    """(원본 폴더, 복사할 파일의 상대 경로). `.git`과 링크는 뺀다."""
    folder = origin.resolve()
    if not folder.is_relative_to(repo.resolve()) or not folder.is_dir():
        raise PackError(f"원본 폴더가 없거나 저장소 밖이다: {origin.name}")
    if not (folder / "SKILL.md").is_file() or is_link(folder / "SKILL.md"):
        raise PackError("원본 폴더에 SKILL.md가 없다")
    files: list[Path] = []
    size = 0
    for current, names, found in os.walk(folder):
        names[:] = [n for n in names if n.lower() != ".git" and n != "__pycache__" and not is_link(Path(current, n))]
        for name in found:
            path = Path(current, name)
            if name.lower() == ".git" or is_link(path):
                continue
            files.append(path.relative_to(folder))
            size += path.stat().st_size
            if len(files) > max_files or size > max_bytes:
                raise PackError(f"팩이 너무 크다 (파일 {max_files}개 · 5MB까지)")
    return folder, files


def replace_folder(
    pack: dict,
    source: Path,
    files: list[Path],
    new_hashes: dict[str, str],
    target: Path,
    warnings: list[str],
    *,
    backup_fn=None,
) -> None:
    """새 폴더를 옆에 만들고 이름 바꾸기로 교체한다. 기존 폴더가 그대로가 아니면 통째 백업으로 옮긴다."""
    new = target.with_name(target.name + ".clew-new")
    old = target.with_name(target.name + ".clew-old")
    mark = {"v": 1, "name": pack["name"], "source": pack["source"], "commit": pack.get("commit"),
            "license": pack["license"], "files": new_hashes}
    if pack.get("bundle"):
        mark["bundle"] = pack["bundle"]
        if pack.get("bundle_path"):
            mark["bundle_path"] = pack["bundle_path"]
    elif pack.get("path"):
        mark["path"] = pack["path"]
    try:
        new.mkdir(parents=True)
        (new / MARK).write_text(json.dumps(mark, ensure_ascii=False) + "\n", encoding="utf-8")
        for relative in files:
            if relative == Path(MARK):
                continue
            (new / relative).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / relative, new / relative)

        if not os.path.lexists(target):
            rename_retry(new, target)
            return

        if is_pristine(target):
            rename_retry(target, old)
            try:
                rename_retry(new, target)
            except OSError:
                rename_retry(old, target)
                raise
            try:
                remove_tree(old)
            except OSError as error:
                warnings.append(f"{old}: 옛 폴더를 지우지 못했다: {error}")
            return

        dest = (backup_fn or backup_folder)(target, target.name)
        try:
            rename_retry(new, target)
        except OSError:
            rename_retry(dest, target)
            raise
        warnings.append(f"{target}: 사용자가 추가 · 수정했거나 판정할 수 없는 파일이 있어 백업으로 옮겼다: {dest}")
    finally:
        if new.exists():
            shutil.rmtree(new, ignore_errors=True)
