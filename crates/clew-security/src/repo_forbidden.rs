//! `secrets.json`의 `forbidden_in_repo` 기반 저장소 내 금지 경로 판정 (`guard.py:is_forbidden_path` 대응).

use clew_contracts::ForbiddenInRepo;

pub(crate) fn matches_forbidden_in_repo(fir: &ForbiddenInRepo, raw_path: &str) -> bool {
    let norm = raw_path.replace('\\', "/").to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }

    // `guard.py`의 이름·확장자·끝 경로 규칙은 `$`로 끝나므로 끝이 `/`가 아닌 경로에만 걸린다.
    if !norm.ends_with('/') {
        let leaf = norm.rsplit('/').next().unwrap_or("");
        if !leaf.is_empty() {
            if fir.names.iter().any(|n| n.eq_ignore_ascii_case(leaf)) {
                return true;
            }
            if fir
                .contains
                .iter()
                .any(|c| leaf.contains(&c.to_ascii_lowercase()))
            {
                return true;
            }
        }
        for tail in &fir.paths {
            let t_low = tail.replace('\\', "/").to_ascii_lowercase();
            if norm == t_low || norm.ends_with(&format!("/{t_low}")) {
                return true;
            }
        }
    }

    let segs: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return false;
    }
    for dir_rule in &fir.dirs {
        let r_segs: Vec<String> = dir_rule
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        if r_segs.is_empty() || segs.len() < r_segs.len() {
            continue;
        }
        for start in 0..=(segs.len() - r_segs.len()) {
            let matched = segs[start..start + r_segs.len()]
                .iter()
                .zip(r_segs.iter())
                .all(|(a, b)| *a == b.as_str());
            if matched {
                // `.clew/backup`은 `guard.py`에서 `.clew/backup/[^/]`이므로 하위 항목이 있어야 걸린다.
                if dir_rule.eq_ignore_ascii_case(".clew/backup")
                    && start + r_segs.len() == segs.len()
                {
                    continue;
                }
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::policy;

    use super::matches_forbidden_in_repo;

    #[test]
    fn matches_forbidden_repo_paths_like_python_guard() {
        let fir = &policy().secrets.forbidden_in_repo;
        assert!(matches_forbidden_in_repo(fir, "oauth_creds.json"));
        assert!(matches_forbidden_in_repo(fir, "sub/mcp_config.json"));
        assert!(matches_forbidden_in_repo(fir, "notes.txt.bak"));
        assert!(matches_forbidden_in_repo(
            fir,
            ".claude/settings.local.json"
        ));
        assert!(matches_forbidden_in_repo(fir, ".clew/backup/snap1.json"));
        assert!(matches_forbidden_in_repo(
            fir,
            "claude-profiles/p1/settings.json"
        ));
        assert!(!matches_forbidden_in_repo(fir, "src/main.rs"));
        assert!(!matches_forbidden_in_repo(fir, ".claude/settings.json"));
    }
}
