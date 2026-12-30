//! CLI · 훅 메시지 언어 판별 및 한국어 기본 번역 도우미 (`clew/core/i18n.py` 대응).
//! 우선순위: `CLEW_LANG`(`"ko"` | `"en"`) > `profile.json` `language`(`"en"`) > 기본 `"ko"`.

use std::env;
use std::path::Path;

use crate::paths::home_dir;
use crate::profile::read_profile_language_at_home;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    Ko,
    En,
}

impl Lang {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ko => "ko",
            Self::En => "en",
        }
    }

    pub const fn is_en(self) -> bool {
        matches!(self, Self::En)
    }
}

pub fn parse_supported_lang(raw: &str) -> Option<Lang> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ko" => Some(Lang::Ko),
        "en" => Some(Lang::En),
        _ => None,
    }
}

/// 환경 변수 값과 `profile.json`의 `language` 값으로부터 최종 언어를 순수 함수로 결정한다.
pub fn resolve_lang_with(env_lang: Option<&str>, profile_lang: Option<&str>) -> Lang {
    if let Some(lang) = env_lang.and_then(parse_supported_lang) {
        return lang;
    }
    match profile_lang {
        Some(raw) if raw.trim().eq_ignore_ascii_case("en") => Lang::En,
        _ => Lang::Ko,
    }
}

pub fn current_lang_for_home(home: &Path, env_lang: Option<&str>) -> Lang {
    if let Some(lang) = env_lang.and_then(parse_supported_lang) {
        return lang;
    }
    let profile_lang = read_profile_language_at_home(home);
    resolve_lang_with(None, Some(&profile_lang))
}

pub fn current_lang() -> Lang {
    let env_val = env::var("CLEW_LANG").ok();
    current_lang_for_home(&home_dir(), env_val.as_deref())
}

pub fn is_en() -> bool {
    current_lang().is_en()
}

pub const fn t_for<'a>(lang: Lang, ko: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::Ko => ko,
        Lang::En => en,
    }
}

/// 현재 언어 설정에 따라 한국어(기본) 또는 영문 문구를 돌려준다.
pub fn t<'a>(ko: &'a str, en: &'a str) -> &'a str {
    t_for(current_lang(), ko, en)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn resolves_korean_default_and_honors_env_over_profile() {
        assert_eq!(resolve_lang_with(None, None), Lang::Ko);
        assert_eq!(resolve_lang_with(None, Some("fr")), Lang::Ko);
        assert_eq!(resolve_lang_with(None, Some(" EN ")), Lang::En);
        assert_eq!(resolve_lang_with(Some("ko"), Some("en")), Lang::Ko);
        assert_eq!(resolve_lang_with(Some("en"), Some("ko")), Lang::En);
        assert_eq!(resolve_lang_with(Some("invalid"), Some("en")), Lang::En);

        assert_eq!(t_for(Lang::Ko, "확인", "Confirm"), "확인");
        assert_eq!(t_for(Lang::En, "확인", "Confirm"), "Confirm");

        let dir = std::env::temp_dir().join(format!("clew-kern-i18n-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let prof_dir = dir.join(".clew").join("profile");
        fs::create_dir_all(&prof_dir).unwrap();
        fs::write(prof_dir.join("profile.json"), r#"{"language":"en"}"#).unwrap();

        assert_eq!(current_lang_for_home(&dir, None), Lang::En);
        assert_eq!(current_lang_for_home(&dir, Some("ko")), Lang::Ko);

        let _ = fs::remove_dir_all(&dir);
    }
}
