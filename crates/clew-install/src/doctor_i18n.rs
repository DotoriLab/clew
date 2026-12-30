//! `clew doctor` 영문(`CLEW_LANG=en` · `language=en`) 출력 번역기 (`clew/commands/doctor.py:14-140` 바이트 일치).

fn state_en(ko: &str) -> Option<&'static str> {
    match ko {
        "설치됨" => Some("installed"),
        "없음" => Some("missing"),
        "꺼짐" => Some("off"),
        "읽지 못함" => Some("unreadable"),
        "검증됨" => Some("verified"),
        "미검증" => Some("unverified"),
        _ => None,
    }
}

fn fired_en(ko: &str) -> &str {
    match ko {
        "발동" => "fired",
        "미발동" => "not fired",
        "미검증" => "unverified",
        "알 수 없음 (수집 꺼짐)" => "unknown (collection off)",
        other => other,
    }
}

pub fn translate_reason_en(reason: &str) -> String {
    match reason {
        "profile 저장소가 없다" => return "profile repository not found".to_string(),
        "profile.json이 없다" => return "profile.json not found".to_string(),
        "state.json에 salt가 없다 (훅이 신호를 모두 버린다)" => {
            return "salt missing in state.json (hooks drop all signals)".to_string()
        }
        "동의 기록이 없어 수집하지 않는다" => {
            return "collection disabled (consent not recorded)".to_string()
        }
        "수집이 멈춰 있다" => return "collection is paused".to_string(),
        "60일 지난 신호가 있다" => return "signals older than 60 days exist".to_string(),
        "git을 실행하지 못했다" => return "failed to run git".to_string(),
        "runtime.json이 없다" => return "runtime.json not found".to_string(),
        "runtime.json을 읽지 못했다" => return "failed to read runtime.json".to_string(),
        "runtime.json에 python 경로가 없다" => {
            return "python path missing in runtime.json".to_string()
        }
        "runtime.json에 dev_repo_root 경로가 없다" => {
            return "dev_repo_root path missing in runtime.json".to_string()
        }
        "runtime.json의 bin_hashes 형식이 틀렸다" => {
            return "invalid bin_hashes format in runtime.json".to_string()
        }
        "runtime.json의 install_mode 형식이 틀렸다" => {
            return "invalid install_mode format in runtime.json".to_string()
        }
        "runtime.json에 clew-hook 해시가 없다" => {
            return "clew-hook hash missing in runtime.json".to_string()
        }
        "runtime.json에 clew-sh 해시가 없다" => {
            return "clew-sh hash missing in runtime.json".to_string()
        }
        "runtime.json에 clew 해시가 없다" => {
            return "clew hash missing in runtime.json".to_string()
        }
        "개발 직결 모드(install_mode=dev)로 설치되어 있다" => {
            return "installed in development direct-link mode (install_mode=dev)".to_string()
        }
        "runtime.json의 slot 모드에는 dev_repo_root를 둘 수 없다" => {
            return "dev_repo_root is not allowed in runtime.json when install_mode=slot"
                .to_string()
        }
        "~/.clew/app/current.txt가 없다" => {
            return "~/.clew/app/current.txt not found".to_string()
        }
        "~/.clew/app/current.txt 형식이 틀렸다" => {
            return "invalid ~/.clew/app/current.txt format".to_string()
        }
        _ => {}
    }

    for (prefix, en_prefix) in [
        (
            "관리 구간이 최신이 아니다: ",
            "managed block is out of date: ",
        ),
        ("profile.json이 깨졌다: ", "profile.json is corrupted: "),
        (
            "profile.json 형식이 틀렸다: ",
            "invalid profile.json format: ",
        ),
        (
            "runtime.json이 링크다: ",
            "runtime.json is a symlink/junction: ",
        ),
        (
            "runtime.json의 dev_repo_root가 절대 경로가 아니다: ",
            "dev_repo_root in runtime.json is not an absolute path: ",
        ),
        (
            "runtime.json의 dev_repo_root가 링크 · 정션이다: ",
            "dev_repo_root in runtime.json is a symlink/junction: ",
        ),
        (
            "runtime.json의 dev_repo_root가 유효한 개발 트리가 아니다: ",
            "dev_repo_root in runtime.json is not a valid dev repo: ",
        ),
        (
            "~/.clew/bin 폴더가 링크 · 정션이다: ",
            "~/.clew/bin directory is a symlink/junction: ",
        ),
        (
            "설치된 실행 파일이 링크다: ",
            "installed binary is a symlink: ",
        ),
        ("설치된 실행 파일이 없다: ", "installed binary not found: "),
        (
            "설치된 실행 파일을 읽지 못했다 ",
            "failed to read installed binary ",
        ),
        (
            "실행 파일 해시가 runtime.json과 다르다 ",
            "binary SHA-256 mismatch with runtime.json ",
        ),
        (
            "실행 파일 해시가 슬롯 manifest.json과 다르다 ",
            "binary SHA-256 mismatch with slot manifest.json ",
        ),
        (
            "슬롯 실행 파일 해시가 manifest.json과 다르다 ",
            "slot binary SHA-256 mismatch with manifest.json ",
        ),
        (
            "슬롯 실행 파일이 없거나 링크다 ",
            "slot binary missing or symlink ",
        ),
        (
            "~/.clew/app 폴더가 링크 · 정션이다: ",
            "~/.clew/app directory is a symlink/junction: ",
        ),
        (
            "~/.clew/app/current.txt가 링크다: ",
            "~/.clew/app/current.txt is a symlink/junction: ",
        ),
        (
            "슬롯 폴더가 링크 · 정션이다: ",
            "slot directory is a symlink/junction: ",
        ),
        ("현재 슬롯 폴더가 없다 ", "active slot directory not found "),
        (
            "슬롯 manifest.json이 링크다: ",
            "slot manifest.json is a symlink/junction: ",
        ),
        (
            "슬롯 manifest.json이 없다: ",
            "slot manifest.json not found: ",
        ),
        (
            "슬롯 manifest.json을 읽지 못했다: ",
            "failed to read slot manifest.json: ",
        ),
        (
            "슬롯 manifest.json 형식이 틀렸다: ",
            "invalid slot manifest.json format: ",
        ),
        ("슬롯 manifest.json 버전(", "slot manifest.json version ("),
        (
            "감사 기록 파일이 링크다: ",
            "audit log file is a symlink/junction: ",
        ),
        (
            "PATH에서 ~/.clew/bin보다 앞쪽에 다른 clew 실행 파일이 있다: ",
            "another clew binary precedes ~/.clew/bin in PATH: ",
        ),
    ] {
        if let Some(rest) = reason.strip_prefix(prefix) {
            return format!("{en_prefix}{rest}");
        }
    }

    if let Some(agent) = reason.strip_suffix(": clew 훅 항목이 없다") {
        return format!("{agent}: clew hook entry missing");
    }
    if let Some(name) = reason
        .strip_prefix("runtime.json의 ")
        .and_then(|s| s.strip_suffix(" 해시 형식이 틀렸다"))
    {
        return format!("invalid {name} hash format in runtime.json");
    }
    if let Some(cnt_str) = reason
        .strip_prefix("미승인 프로젝트 규칙 ")
        .and_then(|s| s.strip_suffix("개가 주입되지 않는다"))
    {
        if let Ok(count) = cnt_str.parse::<usize>() {
            let noun = if count == 1 { "rule is" } else { "rules are" };
            return format!("{count} unapproved project {noun} not injected");
        }
    }
    if let Some(after) = reason.strip_prefix("훅 예외 기록 ") {
        if let Some((cnt_str, folder)) = after.split_once("건이 있다: ") {
            if let Ok(count) = cnt_str.parse::<usize>() {
                let noun = if count == 1 { "record" } else { "records" };
                return format!("{count} hook exception {noun} logged: {folder}");
            }
        }
    }
    if let Some(after) = reason.strip_prefix("평문 MCP 인증 헤더가 있다 (") {
        if let Some((cnt_str, rest)) = after.split_once("건): ") {
            return format!("plaintext MCP auth header detected ({cnt_str}): {rest}");
        }
    }
    if let Some(after) = reason.strip_prefix("에이전트 설정 폴더에 백업 파일이 남아 있다 (")
    {
        if let Some((cnt_str, rest)) = after.split_once("개): ") {
            return format!("leftover backup files in agent config folders ({cnt_str}): {rest}");
        }
    }
    if let Some(after) = reason.strip_prefix("미승인 profile/ 커밋 ") {
        if let Some((cnt_str, rest)) = after.split_once("건이 있다: ") {
            return format!("unapproved profile/ commits detected ({cnt_str}): {rest}");
        }
    }
    if let Some(cnt_str) = reason
        .strip_prefix("PATH에 Python이 없다: .py 검사 꺼짐 (남은 Python 위임 명령 ")
        .and_then(|s| s.strip_suffix("개)"))
    {
        return format!(
            "Python not found in PATH: .py checks disabled ({cnt_str} Python-delegated commands remaining)"
        );
    }

    reason.to_string()
}

pub fn translate_fix_en(fix: &str) -> &str {
    match fix {
        "clew pending (큐 명령이 시작할 때 지운다)" => {
            "clew pending (queue commands prune old signals on start)"
        }
        "/evolve 또는 clew rollback" => "/evolve or clew rollback",
        "clew uninstall을 다시 실행한다" => "run `clew uninstall` again",
        "cargo xtask install을 다시 실행한다" => "run cargo xtask install again",
        "clew update --bundle <묶음 경로>" => "clew update --bundle <bundle-path>",
        "clew project list로 확인 후 clew project add로 다시 승인한다" => {
            "check with `clew project list` and re-approve with `clew project add`"
        }
        "기록의 handler와 error를 보고 원인을 고친 뒤 hook_errors.*.jsonl* 파일만 지운다" => {
            "inspect `handler` and `error` in the log, fix the cause, then delete only the `hook_errors.*.jsonl*` files"
        }
        "인증 헤더 값을 ${ENV_VAR} 같은 환경 변수 참조로 바꾸고 노출된 키를 재발급한다" => {
            "replace auth header values with environment variable references (e.g. ${ENV_VAR}) and rotate exposed keys"
        }
        "내용을 확인한 뒤 불필요한 *.bak* 백업 파일을 정리한다" => {
            "review and remove unnecessary *.bak* backup files"
        }
        "profile 저장소의 직접 커밋을 확인하고 clew rollback 또는 재승인한다" => {
            "inspect direct commits in profile repository and run clew rollback or re-approve"
        }
        "정식 로컬 사본으로 전환하려면 cargo xtask install을 실행한다" => {
            "run cargo xtask install to switch to an isolated local installation"
        }
        "Python 3.11 이상을 설치하고 PATH에 등록한다" => {
            "install Python 3.11+ and add it to PATH"
        }
        "이름이 겹치는 실행 파일을 치우거나 PATH에서 ~/.clew/bin을 앞으로 옮긴다" => {
            "remove the shadowing binary or move ~/.clew/bin earlier in PATH"
        }
        other => other,
    }
}

pub fn translate_hook_line_en(line: &str) -> String {
    if line.starts_with("  폴백: ") {
        return "  Fallback: check pending proposals with `clew pending`. Codex requires approving hook trust via `/hooks`.".to_string();
    }
    if let Some(rest_raw) = line.strip_prefix("claude: 선택 훅 ") {
        let mut rest = rest_raw.to_string();
        for (ko, en) in [
            ("설치됨", "installed"),
            ("없음", "missing"),
            ("꺼짐", "off"),
            ("건너뜀", "skipped"),
            ("(미검증)", "(unverified)"),
        ] {
            rest = rest.replace(ko, en);
        }
        return format!("claude: optional hooks {rest}");
    }
    if let Some(rest_raw) = line.strip_prefix("선택 파일 ") {
        let mut rest = rest_raw.to_string();
        for (ko, en) in [
            ("설치됨", "installed"),
            ("없음", "missing"),
            ("꺼짐", "off"),
            ("건너뜀", "skipped"),
        ] {
            rest = rest.replace(ko, en);
        }
        return format!("optional files {rest}");
    }

    if let Some((agent, after_hook)) = line.split_once(": 훅 ") {
        if !agent.chars().any(char::is_whitespace) {
            if let Some((inst, ver)) = after_hook.split_once(" · ") {
                if let (Some(inst_en), Some(ver_en)) = (state_en(inst), state_en(ver)) {
                    return format!("{agent}: hooks {inst_en} · {ver_en}");
                }
            }
        }
    }

    let (base, tail_en) = match line.strip_suffix(" (정보: Orca가 동기화하지 않는다)") {
        Some(b) => (b, " (info: not synced by Orca)"),
        None => (line, ""),
    };
    if let Some((path, st_ko)) = base.rsplit_once(": 훅 ") {
        if matches!(st_ko, "설치됨" | "없음" | "읽지 못함") {
            if let Some(st_en) = state_en(st_ko) {
                return format!("{path}: hooks {st_en}{tail_en}");
            }
        }
    }

    line.to_string()
}

pub fn translate_notice_line_en(line: &str) -> String {
    if let Some((agent, rest)) = line.split_once(": 알림 ") {
        if !agent.chars().any(char::is_whitespace) {
            if let Some((how_ko, fired_ko)) = rest.split_once(" · 훅 ") {
                if matches!(how_ko, "훅 알림" | "폴백") {
                    let how = if how_ko == "훅 알림" {
                        "hook"
                    } else {
                        "fallback"
                    };
                    let fired = fired_en(fired_ko);
                    return format!("{agent}: notice {how} · hook {fired}");
                }
            }
        }
    }
    if let Some((agent, err)) = line.split_once(": 훅 상태를 읽지 못했다: ") {
        if !agent.chars().any(char::is_whitespace) {
            return format!("{agent}: failed to read hook status: {err}");
        }
    }
    if let Some(cnt) = line
        .strip_prefix("대기 제안 ")
        .and_then(|s| s.strip_suffix("건"))
    {
        if !cnt.is_empty() && cnt.bytes().all(|b| b.is_ascii_digit()) {
            return format!("Pending proposals: {cnt}");
        }
    }
    if let Some(err) = line.strip_prefix("대기 제안: 확인하지 못했다: ") {
        return format!("Pending proposals: failed to check: {err}");
    }
    line.to_string()
}

pub fn translate_orca_notice_en(line: &str) -> String {
    if let Some(rest) = line.strip_prefix("안내: 아직 clew 훅이 없는 Orca 프로필이 있다: ")
    {
        return format!("Note: Orca profiles without clew hooks yet: {rest}");
    }
    if line == "      Orca 세션을 새로 시작한다." {
        return "      Start a new Orca session.".to_string();
    }
    line.to_string()
}
