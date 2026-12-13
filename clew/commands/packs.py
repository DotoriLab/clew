"""`clew packs [install | remove <name>]`: 외부 스킬 팩."""

import argparse
import sys

from clew.commands.init import confirm, confirm_human
from clew.core import lock, packs
from clew.core.atomic import display_path
from clew.core.profile_repo import GitError


def _version(pack: dict) -> str:
    return pack["commit"][:7] if "commit" in pack else "local"


def _list() -> int:
    manifest = packs.load_manifest()
    manifest_names = {pack["name"] for pack in manifest}
    for pack in manifest:
        summary = packs.pack_summary_state(pack)
        print(f"{pack['name']}  {pack['license']}  {_version(pack)}  {','.join(pack['agents'])}  {summary}")
    folders, _ = packs.all_installed_folders()
    externals: dict[str, str] = {}
    for folder in folders:
        if folder.name.startswith("."):
            continue
        mark = packs._read_mark(folder)
        bundle_name = mark.get("bundle")
        name = bundle_name if isinstance(bundle_name, str) and bundle_name else mark.get("name")
        if not isinstance(name, str) or not name or name in manifest_names or name in externals:
            continue
        commit = mark.get("commit")
        version = commit[:7] if isinstance(commit, str) and commit else "local"
        externals[name] = version
    for name, version in sorted(externals.items()):
        print(f"{name}  external  {version}  -  설치됨 (외부)")
    if not manifest and not externals:
        print("등록된 팩이 없다")
    return 0


def _install(name: str, assume_yes: bool, subpath: str | None = None) -> int:
    pack = next((p for p in packs.load_manifest() if p["name"] == name), None)
    external = False
    if pack is None:
        if "/" not in name:
            print(f"없는 팩이다: {name}", file=sys.stderr)
            return 1
        if assume_yes:
            print("매니페스트 밖 외부 저장소는 --yes를 쓸 수 없다. 사람이 직접 확인한다.", file=sys.stderr)
            return 1
        pack = packs.resolve_github_pack(name, subpath=subpath)
        external = True
    elif subpath is not None:
        print("--path는 외부 GitHub 저장소(<owner/repo>)에서만 쓸 수 있다.", file=sys.stderr)
        return 1
    if external:
        print("경고: 매니페스트 밖 외부 저장소 — 출처와 SHA를 직접 확인한다")
    for field in ("name", "description", "source", "commit", "license"):
        print(f"{field}: {pack.get(field, '(저장소 커밋)')}")
    if "path" in pack:
        print(f"path: {pack['path']}")
    target_lines = [f"  {display_path(folder)} ({packs.state(pack, folder)})" for folder in packs.targets(pack)]
    for line in target_lines:
        print(line)
    warnings: list[str] = []
    try:
        if external:
            result = _install_external(pack, target_lines, warnings)
            if result is None:
                return 1
        else:
            if not confirm(assume_yes):
                print("취소했다. 바꾼 것이 없다.")
                return 1
            result = packs.install_bundle(pack, warnings)
        for folder in result.installed:
            print(f"설치: {folder}")
    finally:
        for warning in warnings:
            print(f"경고: {warning}")
    if not result.installed and not result.up_to_date:
        return 1
    return 0


def _install_external(pack: dict, target_lines: list[str], warnings: list[str]) -> packs.InstallResult | None:
    """외부 팩(단일 스킬 또는 플러그인 `skills/*` 묶음)을 임시 폴더에 받아 승인한 본문만 설치한다. 거부하면 None."""
    with packs.stage_pack_bundle(pack, warnings) as items:
        if len(items) == 1 and items[0][0]["name"] == pack["name"]:
            stage = items[0][1]
            summary = packs.stage_summary(stage)
            for line in summary:
                print(line)
            body = "\n".join([
                "매니페스트 밖 외부 저장소 — 출처 · SHA · 본문을 직접 확인한다",
                f"name: {pack['name']}",
                f"source: {pack['source']}",
                f"commit: {pack['commit']}",
                *([f"path: {pack['path']}"] if "path" in pack else []),
                *summary,
                *target_lines,
            ])
            if not confirm_human("clew 외부 스킬 설치", body):
                print("취소했다. 바꾼 것이 없다.")
                return None
            return packs.install(pack, warnings, stage)

        skill_names = ", ".join(sub["name"] for sub, _ in items)
        bundle_lines = [f"외부 플러그인 멀티스킬 묶음 ({len(items)}개): {skill_names}"]
        bundle_targets: list[str] = []
        for sub_pack, sub_stage in items:
            bundle_lines.append(f"\n[{sub_pack['name']}] ({sub_pack.get('path', '')})")
            bundle_lines.extend(packs.stage_summary(sub_stage))
            for folder in packs.targets(sub_pack):
                bundle_targets.append(f"  {display_path(folder)} ({packs.state(sub_pack, folder)})")
        for line in bundle_lines:
            print(line)
        body = "\n".join([
            "매니페스트 밖 외부 플러그인 묶음 — 출처 · SHA · 하위 스킬 본문을 직접 확인한다",
            f"bundle: {pack['name']}",
            f"source: {pack['source']}",
            f"commit: {pack['commit']}",
            *bundle_lines,
            *bundle_targets,
        ])
        if not confirm_human("clew 외부 플러그인 스킬 묶음 설치", body):
            print("취소했다. 바꾼 것이 없다.")
            return None
        installed = []
        up_to_date = []
        for sub_pack, sub_stage in items:
            res = packs.install(sub_pack, warnings, sub_stage)
            installed.extend(res.installed)
            up_to_date.extend(res.up_to_date)
        return packs.InstallResult(installed, warnings, up_to_date)


def _remove(name: str, assume_yes: bool) -> int:
    folders = packs.removable_folders(name)
    if not folders:
        print(f"지울 것이 없다: {name}", file=sys.stderr)
        return 1
    for folder in folders:
        print(f"지울 폴더: {display_path(folder)}")
    if not confirm(assume_yes):
        print("취소했다. 바꾼 것이 없다.")
        return 1
    warnings: list[str] = []
    try:
        removed = packs.remove(name, warnings)
        for folder in removed:
            print(f"지움: {folder}")
    finally:
        for warning in warnings:
            print(f"경고: {warning}")
    return 0 if removed else 1


def _check(name: str | None) -> int:
    rows = packs.check_updates([name] if name else None)
    if not rows:
        print(f"설치된 외부 팩이 없다{f': {name}' if name else ''}")
        return 1 if name else 0
    failed = False
    for row in rows:
        cur = row["current"][:7] if row["current"] else "-"
        lat = row["latest"][:7] if row["latest"] else "-"
        extra = f" ({row['error']})" if row["error"] else ""
        print(f"{row['name']}  {cur}  ->  {lat}  {row['status']}{extra}")
        if row["status"] == "확인 실패":
            failed = True
    return 1 if failed else 0


def _upgrade(name: str | None, upgrade_all: bool) -> int:
    if not name and not upgrade_all:
        print("업그레이드할 팩 이름 또는 --all을 지정한다.", file=sys.stderr)
        return 1
    rows = packs.check_updates([name] if name else None)
    if not rows:
        print(f"설치된 외부 팩이 없다{f': {name}' if name else ''}", file=sys.stderr)
        return 1
    agents = list(packs.profile_repo.read_profile()["agents"])
    upgraded = 0
    for row in rows:
        if row["status"] == "확인 실패":
            print(f"{row['name']}: 원격 확인 실패 ({row['error']})", file=sys.stderr)
            return 1
        if row["status"] == "최신":
            print(f"{row['name']}: 이미 최신이다 ({row['current'][:7]})")
            continue
        pack: dict = {
            "name": row["name"],
            "kind": "skill",
            "description": f"외부 팩 업그레이드 ({row['current'][:7]} -> {row['latest'][:7]})",
            "source": row["source"],
            "commit": row["latest"],
            "license": row["license"],
            "agents": agents,
        }
        if row["path"]:
            pack["path"] = row["path"]
        target_lines = [f"  {display_path(folder)} ({packs.state(pack, folder)})" for folder in packs.targets(pack)]
        warnings: list[str] = []
        try:
            result = _install_external(pack, target_lines, warnings)
            if result is None:
                return 1
            for folder in result.installed:
                print(f"업그레이드: {folder}")
            upgraded += len(result.installed)
        finally:
            for warning in warnings:
                print(f"경고: {warning}")
    return 0


def run(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="clew packs")
    actions = parser.add_subparsers(dest="action")
    install_sub = actions.add_parser("install")
    install_sub.add_argument("name")
    install_sub.add_argument("--path", dest="subpath", default=None, help="외부 GitHub 저장소 안의 스킬 하위 폴더")
    install_sub.add_argument("--yes", action="store_true", help="묻지 않고 진행한다 (매니페스트 팩 전용)")
    remove_sub = actions.add_parser("remove")
    remove_sub.add_argument("name")
    remove_sub.add_argument("--yes", action="store_true", help="묻지 않고 진행한다")
    check_sub = actions.add_parser("check", help="설치된 외부 팩의 업스트림 최신 커밋을 확인한다")
    check_sub.add_argument("name", nargs="?", default=None)
    upgrade_sub = actions.add_parser("upgrade", help="업데이트가 있는 외부 팩을 사람 승인 후 최신 커밋으로 갱신한다")
    upgrade_sub.add_argument("name", nargs="?", default=None)
    upgrade_sub.add_argument("--all", dest="upgrade_all", action="store_true", help="업데이트가 있는 외부 팩을 모두 확인 · 갱신한다")
    args = parser.parse_args(argv)
    try:
        if args.action is None:
            return _list()
        if args.action == "install":
            return _install(args.name, args.yes, args.subpath)
        if args.action == "check":
            return _check(args.name)
        if args.action == "upgrade":
            return _upgrade(args.name, args.upgrade_all)
        return _remove(args.name, args.yes)
    except FileNotFoundError as error:
        print(f"packs 실패: {error} (profile이 없으면 `clew init`을 먼저 실행한다)", file=sys.stderr)
    except lock.Busy as error:
        print(error, file=sys.stderr)
    except (OSError, ValueError, GitError) as error:
        print(f"packs 실패: {error}", file=sys.stderr)
    return 1
