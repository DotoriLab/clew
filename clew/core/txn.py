"""다중 파일 쓰기 트랜잭션: 변경 전 바이트 스냅샷을 저장하고 중간 실패 시 역순 자동 복원한다."""

from pathlib import Path

from clew.core.atomic import write_atomic


class FileTransaction:
    """여러 파일을 원자적으로 갱신하는 컨텍스트 매니저. 예외 시 이전 상태로 되돌린다."""

    def __init__(self) -> None:
        self._snapshots: list[tuple[Path, bytes | None]] = []
        self._seen: set[Path] = set()

    def snapshot(self, path: Path) -> None:
        key = path.resolve(strict=False)
        if key in self._seen:
            return
        self._seen.add(key)
        original = path.read_bytes() if path.is_file() else None
        self._snapshots.append((path, original))

    def write(self, path: Path, data: bytes, *, backup: bool = True) -> None:
        self.snapshot(path)
        write_atomic(path, data, backup=backup)

    def rollback(self) -> list[str]:
        errors: list[str] = []
        for path, original in reversed(self._snapshots):
            try:
                if original is None:
                    path.unlink(missing_ok=True)
                else:
                    write_atomic(path, original, backup=False)
            except OSError as error:
                errors.append(f"{path}: {error}")
        self._snapshots.clear()
        self._seen.clear()
        return errors

    def __enter__(self) -> "FileTransaction":
        return self

    def __exit__(self, exc_type, exc, tb) -> bool:
        if exc_type is not None:
            errors = self.rollback()
            if errors and hasattr(exc, "add_note"):
                exc.add_note(f"FileTransaction 롤백 실패: {'; '.join(errors)}")
        else:
            self._snapshots.clear()
            self._seen.clear()
        return False
