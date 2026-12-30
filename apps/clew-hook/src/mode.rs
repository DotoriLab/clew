//! `clew-kernel::profile` 및 `clew-kernel::i18n`을 통한 훅 프로필 1회 읽기·언어·모드 해석.

use std::env;

use clew_kernel::i18n::{resolve_lang_with, Lang};
use clew_kernel::profile::{read_hook_profile, HookProfile};

pub fn load_hook_profile() -> HookProfile {
    read_hook_profile(clew_security::policy().safety.default_mode)
}

pub fn effective_lang(profile: &HookProfile) -> Lang {
    let env_lang = env::var("CLEW_LANG").ok();
    resolve_lang_with(env_lang.as_deref(), Some(&profile.language))
}

#[cfg(test)]
mod tests {
    use clew_contracts::SafetyMode;
    use clew_kernel::profile::{apply_env_override, parse_profile_mode, resolve_safety_mode_with};

    #[test]
    fn parses_profile_and_enforces_upward_only_env_override() {
        let def = SafetyMode::Warn;
        assert_eq!(parse_profile_mode("", def), SafetyMode::Warn);
        assert_eq!(parse_profile_mode("{broken", def), SafetyMode::Warn);
        assert_eq!(parse_profile_mode("[]", def), SafetyMode::Warn);
        assert_eq!(
            parse_profile_mode(r#"{"safety_gate_mode":"unknown"}"#, def),
            SafetyMode::Warn
        );
        assert_eq!(
            parse_profile_mode(r#"{"safety_gate_mode":123}"#, def),
            SafetyMode::Warn
        );
        assert_eq!(
            parse_profile_mode("\u{feff}{\"safety_gate_mode\":\" DENY \"}", def),
            SafetyMode::Deny
        );
        assert_eq!(
            parse_profile_mode(r#"{"safety_gate_mode":"off"}"#, def),
            SafetyMode::Off
        );

        assert_eq!(
            apply_env_override(SafetyMode::Off, Some("warn")),
            SafetyMode::Warn
        );
        assert_eq!(
            apply_env_override(SafetyMode::Warn, Some("deny")),
            SafetyMode::Deny
        );
        assert_eq!(
            apply_env_override(SafetyMode::Deny, Some("warn")),
            SafetyMode::Deny
        );
        assert_eq!(
            apply_env_override(SafetyMode::Warn, Some("off")),
            SafetyMode::Warn
        );
        assert_eq!(
            apply_env_override(SafetyMode::Warn, Some("invalid")),
            SafetyMode::Warn
        );
        assert_eq!(resolve_safety_mode_with(None, None, def), SafetyMode::Warn);
    }
}
