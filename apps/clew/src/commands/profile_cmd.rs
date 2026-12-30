//! `clew profile export / import` 네이티브 핸들러 (V6-06 · V6-08).

use std::io::Write;
use std::path::{Path, PathBuf};

use clew_consent::{record_profile_commit_locked, ApprovalTier, ConsentAction};
use clew_contracts::Approval;
use clew_kernel::atomic::write_atomic_bytes;
use clew_packs::{
    build_profile_snapshot_at, describe_profile_import_preview_at,
    import_profile_snapshot_locked_at, load_and_validate_profile_snapshot,
    scan_profile_guard_issues, ProfileImportOutcome, ValidatedProfileSnapshot,
};

use crate::cli::CliContext;
use crate::commands::consent_flow::{confirm_with_consent, ensure_tier2_approval_audited_at};
use crate::commands::{is_help_token, match_opt_with_value, write_argparse_error};

const TOP_USAGE: &str = "clew profile [-h] {export,import} ...";
const TOP_PROG: &str = "clew profile";

fn resolve_rel_path(cwd: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

pub(crate) fn apply_profile_import_with_audit(
    home: &Path,
    src_filename: &str,
    snap: &ValidatedProfileSnapshot,
    approval: &Approval,
    preview_summary: &str,
    test_now: Option<&str>,
) -> Result<(ProfileImportOutcome, Option<String>), String> {
    ensure_tier2_approval_audited_at(home, approval, preview_summary)?;
    import_profile_snapshot_locked_at(home, src_filename, snap, approval, |held, head_sha, msg| {
        record_profile_commit_locked(
            home,
            held,
            ApprovalTier::Tier2,
            "approve_rule",
            head_sha,
            Some(approval.method()),
            Some(msg),
            test_now,
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    })
}

fn run_profile_export<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew profile export [-h] [--out OUT]";
    const SUB_PROG: &str = "clew profile export";

    let mut out_opt: Option<String> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;
    let mut idx = 0usize;

    while idx < sub_args.len() {
        let s = sub_args[idx].as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            idx += 1;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = write!(
                    stdout,
                    "usage: {SUB_USAGE}\n\noptions:\n  -h, --help  show this help message and exit\n  --out OUT   저장할 JSON 파일 경로 (생략하면 표준 출력)\n"
                );
                return 0;
            }
            match match_opt_with_value(sub_args, idx, "--out") {
                Ok(Some((val, consumed))) => {
                    out_opt = Some(val.to_string());
                    idx += if consumed { 2 } else { 1 };
                    continue;
                }
                Err(()) => {
                    return write_argparse_error(
                        stderr,
                        SUB_USAGE,
                        SUB_PROG,
                        "argument --out: expected one argument",
                    );
                }
                Ok(None) => {}
            }
        }
        unrecognized.push(s);
        idx += 1;
    }

    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let (snap_val, rule_count, pack_count) = match build_profile_snapshot_at(&ctx.home) {
        Ok(t) => t,
        Err(err) => {
            let _ = writeln!(stderr, "profile export 실패: {err}");
            return 1;
        }
    };
    let payload = match serde_json::to_string_pretty(&snap_val) {
        Ok(s) => format!("{s}\n"),
        Err(err) => {
            let _ = writeln!(stderr, "profile export 실패: {err}");
            return 1;
        }
    };

    let mut issues = scan_profile_guard_issues(&payload, "snapshot");
    if issues.is_empty() {
        if let Some(rules_obj) = snap_val.get("rules").and_then(serde_json::Value::as_object) {
            for (rname, rval) in rules_obj {
                if let Some(rbody) = rval.as_str() {
                    issues.extend(scan_profile_guard_issues(rbody, rname));
                }
            }
        }
    }
    if !issues.is_empty() {
        let _ = writeln!(
            stderr,
            "비밀값 또는 개인 경로가 감지돼 내보내기를 차단했다:"
        );
        for line in issues.iter().take(10) {
            let _ = writeln!(stderr, "  - {line}");
        }
        return 1;
    }

    if let Some(out_raw) = out_opt {
        let out_path = resolve_rel_path(&ctx.cwd, &out_raw);
        if let Err(err) = write_atomic_bytes(&out_path, payload.as_bytes(), false) {
            let _ = writeln!(stderr, "profile export 실패: {err}");
            return 1;
        }
        let _ = writeln!(
            stdout,
            "내보냄: {out_raw} (규칙 {rule_count}개 · 팩 {pack_count}개)"
        );
    } else {
        let _ = write!(stdout, "{payload}");
    }
    0
}

fn run_profile_import<WOut: Write, WErr: Write>(
    sub_args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    const SUB_USAGE: &str = "clew profile import [-h] file";
    const SUB_PROG: &str = "clew profile import";

    let mut file_opt: Option<&str> = None;
    let mut unrecognized = Vec::new();
    let mut after_dd = false;

    for arg in sub_args {
        let s = arg.as_str();
        if !after_dd && s == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd {
            if is_help_token(s) {
                let _ = write!(
                    stdout,
                    "usage: {SUB_USAGE}\n\npositional arguments:\n  file        가져올 스냅샷 JSON 파일 경로\n\noptions:\n  -h, --help  show this help message and exit\n"
                );
                return 0;
            }
            if s.starts_with('-') {
                unrecognized.push(s);
                continue;
            }
        }
        if file_opt.is_none() {
            file_opt = Some(s);
        } else {
            unrecognized.push(s);
        }
    }

    let Some(raw_file) = file_opt else {
        return write_argparse_error(
            stderr,
            SUB_USAGE,
            SUB_PROG,
            "the following arguments are required: file",
        );
    };
    if !unrecognized.is_empty() {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("unrecognized arguments: {}", unrecognized.join(" ")),
        );
    }

    let src_path = resolve_rel_path(&ctx.cwd, raw_file);
    let snap = match load_and_validate_profile_snapshot(&src_path) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "profile import 실패: {err}");
            return 1;
        }
    };

    let preview = describe_profile_import_preview_at(&ctx.home, raw_file, &snap);
    let _ = writeln!(stdout, "{preview}");

    let Some(approval) = confirm_with_consent(
        ctx,
        &ConsentAction::ApproveOrRewriteRule,
        false,
        "clew profile import",
        &preview,
        vec![ctx.home.join(".clew")],
        stdout,
        stderr,
    ) else {
        let _ = writeln!(stdout, "취소했다. 바꾼 것이 없다.");
        return 1;
    };

    let src_filename = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("snapshot.json");
    match apply_profile_import_with_audit(
        &ctx.home,
        src_filename,
        &snap,
        &approval,
        &preview,
        ctx.test_now.as_deref(),
    ) {
        Ok((outcome, None)) => {
            let _ = writeln!(
                stdout,
                "가져오기 끝 (규칙 {}개 반영). `clew sync`로 에이전트 지시 파일에 적용한다.",
                outcome.rule_count
            );
            if !snap.packs.is_empty() {
                let cmds = snap
                    .packs
                    .iter()
                    .take(5)
                    .map(|p| format!("clew packs install {p}"))
                    .collect::<Vec<_>>()
                    .join(" / ");
                let _ = writeln!(stdout, "팩 설치: {cmds}");
            }
            0
        }
        Ok((_, Some(audit_err))) => {
            let _ = writeln!(
                stderr,
                "커밋됨 · 감사 기록 실패: {audit_err} (`clew sync`로 에이전트 지시 파일에 적용한다)"
            );
            1
        }
        Err(err) => {
            let _ = writeln!(stderr, "profile import 실패: {err}");
            1
        }
    }
}

pub fn run_profile<WOut: Write, WErr: Write>(
    args: &[String],
    ctx: &CliContext,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> i32 {
    let Some(first) = args.first().map(String::as_str) else {
        return write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            "the following arguments are required: action",
        );
    };
    if is_help_token(first) {
        let _ = write!(
            stdout,
            "usage: {TOP_USAGE}\n\npositional arguments:\n  {{export,import}}\n    export          비밀값·개인 경로를 제외한 프로필 스냅샷 내보내기\n    import          스냅샷 JSON에서 프로필과 규칙 가져오기 (사람 승인 필요)\n\noptions:\n  -h, --help        show this help message and exit\n"
        );
        return 0;
    }
    match first {
        "export" => run_profile_export(&args[1..], ctx, stdout, stderr),
        "import" => run_profile_import(&args[1..], ctx, stdout, stderr),
        other if other.starts_with('-') => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            "the following arguments are required: action",
        ),
        other => write_argparse_error(
            stderr,
            TOP_USAGE,
            TOP_PROG,
            &format!("argument action: invalid choice: '{other}' (choose from export, import)"),
        ),
    }
}
