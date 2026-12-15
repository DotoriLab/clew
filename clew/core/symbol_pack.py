"""0-토큰 Python AST 심볼 체크리스트 패커 & 누락 검증기(`clew probe pack`). 순수 stdlib."""

import ast
from pathlib import Path


def extract_symbols(path: Path) -> list[dict]:
    """Python 파일에서 최상위 클래스·함수·메서드 심볼 목록을 결정론적으로 추출한다."""
    source = path.read_text(encoding="utf-8-sig", errors="replace")
    tree = ast.parse(source, filename=str(path))
    symbols: list[dict] = []
    for node in tree.body:
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            symbols.append({"kind": "func", "name": node.name, "line": node.lineno})
        elif isinstance(node, ast.ClassDef):
            symbols.append({"kind": "class", "name": node.name, "line": node.lineno})
            for child in node.body:
                if isinstance(child, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    symbols.append({"kind": "method", "name": f"{node.name}.{child.name}", "line": child.lineno})
    return symbols


def pack_paths(paths: list[Path], base_dir: Path | None = None) -> dict:
    root = (base_dir or Path.cwd()).resolve()
    files: dict[str, list[dict]] = {}
    for raw in paths:
        target = raw if raw.is_absolute() else (root / raw)
        candidates = sorted(target.rglob("*.py")) if target.is_dir() else [target]
        for path in candidates:
            if not path.is_file() or path.suffix != ".py" or "__pycache__" in path.parts:
                continue
            try:
                rel = path.resolve().relative_to(root).as_posix()
            except ValueError:
                rel = path.name
            try:
                files[rel] = extract_symbols(path)
            except SyntaxError as err:
                files[rel] = [{"kind": "syntax_error", "name": f"<SyntaxError: {err.msg}>", "line": err.lineno or 0}]
    return {"v": 1, "files": files}


def verify_pack(snapshot: dict, base_dir: Path | None = None) -> list[str]:
    """리팩터링 전 스냅샷 대비 사라진 파일·심볼을 모두 보고한다."""
    root = (base_dir or Path.cwd()).resolve()
    missing: list[str] = []
    files = snapshot.get("files") if isinstance(snapshot.get("files"), dict) else {}
    for rel, expected in sorted(files.items()):
        path = root / rel
        if not path.is_file():
            missing.append(f"{rel}: 파일 사라짐")
            continue
        try:
            current = {s["name"] for s in extract_symbols(path)}
        except SyntaxError as err:
            missing.append(f"{rel}: 구문 오류 ({err.msg})")
            continue
        for sym in expected:
            name = sym.get("name", "")
            if name and name not in current:
                missing.append(f"{rel}: 심볼 누락 `{name}` (원래 L{sym.get('line', '?')})")
    return missing
