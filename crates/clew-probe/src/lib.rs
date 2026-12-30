#![forbid(unsafe_code)]
//! clew L2 사전 검증 도메인(`clew probe`): git diff 정적 위험 분석(`diff_probe`),
//! 결정 D10 Python AST 심볼 체크리스트 추출·검증(`symbol_pack`), 브라우저 DOM 물리 결함 검사 JS(`ui_probe_js`).

pub mod diff_probe;
pub mod symbol_pack;
pub mod ui_probe_js;

pub use diff_probe::{
    analyze_diff, format_report, run_git_diff, DiffReport, LARGE_DELETE_LINES, MAX_DIFF_BYTES,
};
pub use symbol_pack::{
    encode_snapshot_pretty, pack_paths_at, pack_paths_with_exe, verify_pack_at,
    verify_pack_with_exe, PackSnapshot, SymbolEntry, SymbolPackOutcome, PYTHON_NO_INSTALL_NOTICE,
};
pub use ui_probe_js::UI_PROBE_JS;
