use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub use crate::portable_regex::validate_portable_regex;
pub use crate::value_rule::{ValueFilter, ValueKind, ValueRule};
use crate::{
    attached_only_name, validate_non_empty, validate_non_empty_items, validate_option_list,
    validate_option_name, validate_optional_char_class, validate_program_names, ContractError,
    Shell, Verdict, BUILTIN_RULE_IDS,
};

/// `policy/secrets.json`의 비밀 경로 · 읽기 도구 · 비밀 값 정책 정본 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretsPolicy {
    /// 정책 데이터 형식 버전 (`1`).
    pub version: u32,
    /// 비밀 파일 · 값 접근이 걸렸을 때의 판정 (`allow` 불가).
    pub verdict: Verdict,
    /// 파일 이름 조각으로 비밀 파일을 가리는 규칙.
    pub names: SecretNames,
    /// 가장 먼저 검사하여 걸리면 비밀이 아닌 것으로 통과시키는 안전 접미사 목록.
    pub safe_suffix: Vec<String>,
    /// 경로 조각과 비밀 폴더 자체에 대한 규칙.
    pub paths: SecretPaths,
    /// 특정 상위 폴더 안에 있을 때만 비밀로 보는 파일 이름 규칙 목록.
    pub in_dir: Vec<InDirRule>,
    /// 글롭 패턴이 비밀 이름만 가리키는지 판별할 때 쓰는 견본 목록.
    pub glob_samples: GlobSamples,
    /// 파일이나 폴더 내용을 읽는 도구와 인자 역할 표.
    pub readers: Vec<ReaderSpec>,
    /// 저장소에 커밋하면 안 되는 파일 · 폴더 이름 목록 (읽기 규칙이 아님).
    pub forbidden_in_repo: ForbiddenInRepo,
    /// 텍스트 안의 비밀 값과 개인정보를 찾는 정규식 규칙 목록.
    pub values: Vec<ValueRule>,
}

/// 소문자로 다듬은 마지막 파일 이름 조각에 적용하는 비밀 이름 규칙 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretNames {
    /// 파일 이름 전체가 일치하면 비밀인 목록 (`secret_filename` 이관).
    pub exact: Vec<String>,
    /// 파일 이름이 이 글자로 시작하면 비밀인 접두사 목록 (`secret_filename` 이관).
    pub prefix: Vec<String>,
    /// 파일 이름이 접미사보다 길고 이 글자로 끝나면 비밀인 접미사 목록 (`.` 시작 이름은 `.env` 제외).
    pub suffix: Vec<String>,
    /// `suffix`에 걸리더라도 비밀이 아닌 것으로 제외할 이름 목록 (`process.env` 등).
    pub suffix_not: Vec<String>,
    /// 파일 이름에 포함되면 백업 비밀 파일로 보는 조각 목록 (`.bak` 등).
    pub backup_contains: Vec<String>,
}

/// 경로 단위로 비밀 대상과 비밀 폴더를 지정하는 규칙 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretPaths {
    /// 경로의 끝 조각들이 이 값과 같으면 비밀인 목록 (`.aws/credentials`).
    pub tail: Vec<String>,
    /// 폴더 조각에 이 값이 이어서 나오면 그 아래 파일이 모두 비밀인 목록 (폴더 자신은 `dirs`가 맡음).
    pub inside: Vec<String>,
    /// 링크 원본이나 재귀 복사 · 묶기의 원본으로 적으면 차단할 비밀 폴더 목록.
    pub dirs: Vec<String>,
}

/// 특정 폴더 조각과 함께 쓰일 때 비밀이 되는 파일 이름 규칙 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InDirRule {
    /// 비교할 파일 이름 (`auth.json` 등).
    pub name: String,
    /// 폴더를 적지 않았거나 `./` · `~/`뿐일 때도 비밀로 볼지 여부.
    #[serde(default)]
    pub bare: bool,
    /// 상위 폴더 조각 가운데 하나라도 맞으면 비밀로 보는 조건 목록.
    pub dirs: Vec<DirMatch>,
}

/// 상위 폴더 조각 일치 방식 (`exact` 전체 일치 또는 `contains` 부분 포함, 명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirMatch {
    Exact(String),
    Contains(String),
}

/// 비밀 전용 글롭과 폴더 확인 단락 여부를 판별하는 파일 이름 견본 묶음 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobSamples {
    /// 글롭이 하나 이상 맞춰야 하는 비밀 파일 이름 견본 목록.
    pub secret: Vec<String>,
    /// 글롭이 하나도 맞추지 않아야 하는 보통 파일 이름 견본 목록.
    pub plain: Vec<String>,
    /// 포함 필터가 비밀 파일에 맞을 가능성이 있는지 판별하는 폴더 확인용 견본 목록.
    pub walk: Vec<String>,
}

/// 읽기 도구 인자의 역할 9종 (명세 3.5절).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArgRole {
    Read,
    WriteDest,
    Pattern,
    /// 파일이 아닌 값. 비밀 이름이 오면 막는다 (닫힘 쪽).
    Skip,
    /// 파일 이름이지만 내용을 읽지 않는 자리. 늘 통과한다.
    Name,
    DirRead,
    LinkSrc,
    AtRead,
    Url,
}

/// 읽기 도구의 동작 분류 7종 (명세 3.5절).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderKind {
    Search,
    Copy,
    Archive,
    Upload,
    Interpreter,
    Rename,
    Emit,
}

/// 파일 내용을 읽거나 전달하는 도구의 인자 · 옵션 해석 규칙 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReaderSpec {
    /// 매칭할 읽기 도구 이름 목록.
    pub names: Vec<String>,
    /// 이 도구를 매칭할 셸 목록 (명세 3.4절의 `shell` 규칙; 비어 있으면 모든 셸).
    #[serde(default)]
    pub shell: Vec<Shell>,
    /// 특수 판정 규칙을 적용할 도구 갈래.
    #[serde(default)]
    pub kind: Option<ReaderKind>,
    /// TS 규칙 생성기가 단순 읽기 동사 목록에 포함할지 여부 (명세 3.5 · 3.11절).
    #[serde(default)]
    pub simple: bool,
    /// 짧은 옵션을 묶어 쓸 수 있는지 여부 (명세 3.4절의 `bundle` 규칙).
    #[serde(default)]
    pub bundle: bool,
    /// 옵션이 `/`로 시작하며 붙여 쓴 것도 나누는지 여부 (명세 3.4절의 `slash` 규칙).
    #[serde(default)]
    pub slash: bool,
    /// 옵션 이름의 대소문자를 가리지 않는지 여부 (`shell`을 적지 않은 PowerShell 도구용).
    #[serde(default)]
    pub fold: bool,
    /// 프로그램 자리에서만 읽기 도구로 보는지 여부 (`npm install`의 `install` 등).
    #[serde(default)]
    pub first_only: bool,
    /// 첫 위치 인자의 역할 (없으면 기본값 `read`).
    #[serde(default)]
    pub first: Option<ArgRole>,
    /// 나머지 위치 인자의 역할 (없으면 기본값 `read`).
    #[serde(default)]
    pub rest: Option<ArgRole>,
    /// 위치 인자가 2개 이상일 때 마지막 위치 인자의 역할 (없으면 기본값 `read`).
    #[serde(default)]
    pub last: Option<ArgRole>,
    /// `opts`에 없는 옵션의 값이 가질 역할 (없으면 `=` 뒤의 값은 `read`).
    #[serde(default)]
    pub default_opt: Option<ArgRole>,
    /// 값을 먹는 옵션 이름과 그 값의 역할 표.
    #[serde(default)]
    pub opts: BTreeMap<String, ArgRole>,
    /// `이름=값` 꼴 인자(`dd`의 `if` · `of` 등)의 키별 역할 표.
    #[serde(default)]
    pub key_value: BTreeMap<String, ArgRole>,
    /// 있으면 `first`를 쓰지 않고 그 자리의 인자를 `rest`로 보게 하는 옵션 목록.
    #[serde(default)]
    pub drop_first_if: Vec<String>,
    /// 있으면 `last`를 쓰지 않고 그 자리의 인자를 `rest`로 보게 하는 옵션 목록.
    #[serde(default)]
    pub drop_last_if: Vec<String>,
    /// 비어 있지 않으면 이 가운데 하나가 있을 때만 `dir_read`가 폴더 안을 보게 하는 옵션 목록.
    #[serde(default)]
    pub recursive_if: Vec<String>,
    /// 하나라도 있어야 읽기로 판정하게 하는 옵션 목록.
    #[serde(default)]
    pub needs_any: Vec<String>,
    /// 있으면 읽기가 아닌 것으로 통과시키는 옵션 목록 (`force_if`보다 우선순위 낮음).
    #[serde(default)]
    pub pass_if: Vec<String>,
    /// 있으면 `pass_if` · `needs_any`보다 우선해 늘 읽기로 보는 옵션 목록.
    #[serde(default)]
    pub force_if: Vec<String>,
    /// 값이 코드 문자열이어서 안쪽 따옴표 토큰의 비밀 이름을 검사할 옵션 목록 (`python -c` 등).
    #[serde(default)]
    pub code_opts: Vec<String>,
    /// 하위 명령별 읽기 인자 · 옵션 규칙 표 (`git` 하위 명령 등).
    #[serde(default)]
    pub sub: BTreeMap<String, SubReaderSpec>,
}

/// 읽기 도구 하위 명령의 인자 · 옵션 해석 규칙 (명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubReaderSpec {
    /// 하위 명령의 특수 판정 갈래.
    #[serde(default)]
    pub kind: Option<ReaderKind>,
    /// 첫 위치 인자의 역할 (없으면 기본값 `read`).
    #[serde(default)]
    pub first: Option<ArgRole>,
    /// 나머지 위치 인자의 역할 (없으면 기본값 `read`).
    #[serde(default)]
    pub rest: Option<ArgRole>,
    /// 위치 인자가 2개 이상일 때 마지막 위치 인자의 역할 (없으면 기본값 `read`).
    #[serde(default)]
    pub last: Option<ArgRole>,
    /// `opts`에 없는 옵션의 값이 가질 역할.
    #[serde(default)]
    pub default_opt: Option<ArgRole>,
    /// 값을 먹는 옵션 이름과 그 값의 역할 표.
    #[serde(default)]
    pub opts: BTreeMap<String, ArgRole>,
    /// `이름=값` 꼴 인자의 키별 역할 표.
    #[serde(default)]
    pub key_value: BTreeMap<String, ArgRole>,
    /// 있으면 `first` 대신 `rest`를 쓰게 하는 옵션 목록.
    #[serde(default)]
    pub drop_first_if: Vec<String>,
    /// 있으면 `last` 대신 `rest`를 쓰게 하는 옵션 목록.
    #[serde(default)]
    pub drop_last_if: Vec<String>,
    /// 있으면 `dir_read`가 폴더 안을 보게 하는 재귀 옵션 목록.
    #[serde(default)]
    pub recursive_if: Vec<String>,
    /// 하나라도 있어야 읽기로 판정하게 하는 옵션 목록.
    #[serde(default)]
    pub needs_any: Vec<String>,
    /// 있으면 읽기가 아닌 것으로 통과시키는 옵션 목록.
    #[serde(default)]
    pub pass_if: Vec<String>,
    /// 있으면 `pass_if` · `needs_any`보다 우선해 늘 읽기로 보는 옵션 목록.
    #[serde(default)]
    pub force_if: Vec<String>,
    /// 중첩 하위 명령별 읽기 규칙 표.
    #[serde(default)]
    pub sub: BTreeMap<String, SubReaderSpec>,
}

/// 저장소에 커밋하면 안 되는 파일 · 폴더 이름 목록 (`guard.py`의 `_FORBIDDEN_PATH` 이관, 명세 3.5절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForbiddenInRepo {
    /// 경로의 마지막 조각 전체가 같으면 걸리는 이름 목록.
    pub names: Vec<String>,
    /// 경로의 마지막 조각에 들어 있으면 걸리는 글자 목록.
    pub contains: Vec<String>,
    /// 경로의 끝 조각들이 같으면 걸리는 경로 목록.
    pub paths: Vec<String>,
    /// 그 폴더 자신이거나 그 아래면 깊이와 상관없이 걸리는 폴더 목록.
    pub dirs: Vec<String>,
}

/// `-p[ath]`처럼 적은 옵션이 받는 이름을 모두 편다. "붙인 값만" 표기(`/c:`)는 끝 글자를 뗀다.
fn option_spellings(opt: &str, fold: bool) -> Vec<String> {
    let opt = attached_only_name(opt).unwrap_or(opt);
    let opt = if fold {
        opt.to_ascii_lowercase()
    } else {
        opt.to_string()
    };
    let Some((head, tail)) = opt.split_once('[') else {
        return vec![opt];
    };
    let tail = tail.trim_end_matches(']');
    let mut out = vec![head.to_string()];
    for (i, c) in tail.char_indices() {
        out.push(format!("{head}{}", &tail[..i + c.len_utf8()]));
    }
    out
}

/// 한 이름을 두 옵션이 함께 받으면 거부한다. 어느 역할이 쓰일지 정해지지 않기 때문이다.
fn validate_distinct_options(
    scope: &str,
    opts: &BTreeMap<String, ArgRole>,
    fold: bool,
) -> Result<(), ContractError> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for opt in opts.keys() {
        for name in option_spellings(opt, fold) {
            if let Some(other) = seen.insert(name.clone(), opt) {
                return Err(ContractError::Validation(format!(
                    "{scope}.opts의 '{other}'와 '{opt}'가 같은 이름 '{name}'을 받음"
                )));
            }
        }
    }
    Ok(())
}

fn validate_reader_fields(
    scope: &str,
    opts: &BTreeMap<String, ArgRole>,
    key_value: &BTreeMap<String, ArgRole>,
    option_lists: &[(&str, &[String])],
    sub: &BTreeMap<String, SubReaderSpec>,
    fold: bool,
) -> Result<(), ContractError> {
    for opt in opts.keys() {
        validate_option_name(&format!("{scope}.opts"), opt)?;
    }
    validate_distinct_options(scope, opts, fold)?;
    for key in key_value.keys() {
        validate_non_empty(&format!("{scope}.key_value"), key)?;
    }
    for (name, list) in option_lists {
        validate_option_list(&format!("{scope}.{name}"), list)?;
    }
    for (sub_name, sub_spec) in sub {
        validate_non_empty(&format!("{scope}.sub 키"), sub_name)?;
        sub_spec.validate(&format!("{scope}.sub.{sub_name}"), fold)?;
    }
    Ok(())
}

impl ReaderSpec {
    /// 옵션 이름의 대소문자를 가리지 않는지 (명세 3.4절의 셸별 규칙).
    fn folds_options(&self) -> bool {
        self.fold
            || self.slash
            || (!self.shell.is_empty()
                && self
                    .shell
                    .iter()
                    .all(|s| matches!(s, Shell::PowerShell | Shell::Cmd)))
    }
}

impl SubReaderSpec {
    /// `fold`는 바깥 항목에서 물려받은 값이다.
    fn validate(&self, scope: &str, fold: bool) -> Result<(), ContractError> {
        validate_reader_fields(
            scope,
            &self.opts,
            &self.key_value,
            &[
                ("drop_first_if", &self.drop_first_if),
                ("drop_last_if", &self.drop_last_if),
                ("recursive_if", &self.recursive_if),
                ("needs_any", &self.needs_any),
                ("pass_if", &self.pass_if),
                ("force_if", &self.force_if),
            ],
            &self.sub,
            fold,
        )
    }
}

impl SecretsPolicy {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.version != 1 {
            return Err(ContractError::Validation(format!(
                "지원하지 않는 secrets.json version: {}",
                self.version
            )));
        }
        if self.verdict == Verdict::Allow {
            return Err(ContractError::Validation(
                "secrets.json의 verdict는 allow일 수 없음".to_string(),
            ));
        }

        for (label, list) in [
            ("names.exact", &self.names.exact),
            ("names.prefix", &self.names.prefix),
            ("names.suffix", &self.names.suffix),
            ("names.suffix_not", &self.names.suffix_not),
            ("names.backup_contains", &self.names.backup_contains),
            ("safe_suffix", &self.safe_suffix),
            ("paths.tail", &self.paths.tail),
            ("paths.inside", &self.paths.inside),
            ("paths.dirs", &self.paths.dirs),
            ("glob_samples.secret", &self.glob_samples.secret),
            ("glob_samples.plain", &self.glob_samples.plain),
            ("glob_samples.walk", &self.glob_samples.walk),
            ("forbidden_in_repo.names", &self.forbidden_in_repo.names),
            (
                "forbidden_in_repo.contains",
                &self.forbidden_in_repo.contains,
            ),
            ("forbidden_in_repo.paths", &self.forbidden_in_repo.paths),
            ("forbidden_in_repo.dirs", &self.forbidden_in_repo.dirs),
        ] {
            validate_non_empty_items(label, list)?;
        }

        for rule in &self.in_dir {
            if rule.name.is_empty() || rule.dirs.is_empty() {
                return Err(ContractError::Validation(
                    "in_dir 항목의 name과 dirs는 비어 있을 수 없음".to_string(),
                ));
            }
            for DirMatch::Exact(s) | DirMatch::Contains(s) in &rule.dirs {
                validate_non_empty("in_dir.dirs", s)?;
            }
        }

        self.validate_walk_samples()?;

        // 이 목록이 비면 비밀 검사가 조용히 꺼진다.
        if self.names.exact.is_empty() || self.readers.is_empty() || self.values.is_empty() {
            return Err(ContractError::Validation(
                "secrets.json의 names.exact · readers · values는 비어 있을 수 없음".to_string(),
            ));
        }
        for (i, reader) in self.readers.iter().enumerate() {
            validate_program_names("readers.names", &reader.names)?;
            validate_reader_fields(
                &format!("readers.{}", reader.names[0]),
                &reader.opts,
                &reader.key_value,
                &[
                    ("drop_first_if", &reader.drop_first_if),
                    ("drop_last_if", &reader.drop_last_if),
                    ("recursive_if", &reader.recursive_if),
                    ("needs_any", &reader.needs_any),
                    ("pass_if", &reader.pass_if),
                    ("force_if", &reader.force_if),
                    ("code_opts", &reader.code_opts),
                ],
                &reader.sub,
                reader.folds_options(),
            )?;
            for other in &self.readers[..i] {
                let same_shell = reader.shell.is_empty()
                    || other.shell.is_empty()
                    || reader.shell.iter().any(|s| other.shell.contains(s));
                let dup = reader.names.iter().find(|n| other.names.contains(n));
                if let (true, Some(name)) = (same_shell, dup) {
                    return Err(ContractError::Validation(format!(
                        "같은 셸에서 읽기 도구 이름이 겹침: {name}"
                    )));
                }
            }
        }

        let reserved: BTreeSet<&str> = BUILTIN_RULE_IDS.iter().copied().collect();
        let mut seen_ids = BTreeSet::new();
        for val in &self.values {
            validate_non_empty("values.id", &val.id)?;
            if reserved.contains(val.id.as_str()) {
                return Err(ContractError::Validation(format!(
                    "예약된 규칙 id와 충돌함: {}",
                    val.id
                )));
            }
            if !seen_ids.insert(val.id.as_str()) {
                return Err(ContractError::Validation(format!(
                    "secrets.json에 중복된 규칙 id: {}",
                    val.id
                )));
            }
            validate_non_empty(&format!("values.{}.pattern", val.id), &val.pattern)?;
            if !val.flags.is_empty() && val.flags != "i" {
                return Err(ContractError::Validation(format!(
                    "values.{}의 허용되지 않은 flags: {}",
                    val.id, val.flags
                )));
            }
            let capture_groups = validate_portable_regex(&val.pattern)?;
            if capture_groups >= 3 {
                return Err(ContractError::Validation(format!(
                    "values.{}의 캡처 그룹이 3개 이상임 ({capture_groups}개)",
                    val.id
                )));
            }
            validate_optional_char_class(&val.before_not)?;
            validate_optional_char_class(&val.after_not)?;
        }
        Ok(())
    }

    fn validate_walk_samples(&self) -> Result<(), ContractError> {
        let walk_low: Vec<String> = self
            .glob_samples
            .walk
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        let walk_set: BTreeSet<&str> = walk_low.iter().map(String::as_str).collect();

        // `safe_suffix`는 가장 먼저 보므로, 비밀 견본을 푸는 값이 들어가면 그 이름이 통과한다.
        for suf in &self.safe_suffix {
            let low = suf.to_ascii_lowercase();
            if let Some(hit) = walk_low.iter().find(|w| w.ends_with(&low)) {
                return Err(ContractError::Validation(format!(
                    "safe_suffix의 '{suf}'가 비밀 이름 '{hit}'을 통과시킴"
                )));
            }
        }
        for exact in &self.names.exact {
            let low = exact.to_ascii_lowercase();
            if !walk_set.contains(low.as_str()) {
                return Err(ContractError::Validation(format!(
                    "names.exact의 '{exact}'가 glob_samples.walk에 없음"
                )));
            }
        }
        for rule in &self.in_dir {
            let low = rule.name.to_ascii_lowercase();
            if !walk_set.contains(low.as_str()) {
                return Err(ContractError::Validation(format!(
                    "in_dir의 '{}'가 glob_samples.walk에 없음",
                    rule.name
                )));
            }
        }
        for tail in &self.paths.tail {
            if let Some(leaf) = tail.rsplit(['/', '\\']).find(|p| !p.is_empty()) {
                let low = leaf.to_ascii_lowercase();
                if !walk_set.contains(low.as_str()) {
                    return Err(ContractError::Validation(format!(
                        "paths.tail('{tail}')의 끝 조각 '{leaf}'가 glob_samples.walk에 없음"
                    )));
                }
            }
        }
        for pre in &self.names.prefix {
            let low = pre.to_ascii_lowercase();
            if !walk_low.iter().any(|w| w.starts_with(&low)) {
                return Err(ContractError::Validation(format!(
                    "names.prefix의 '{pre}'에 맞는 견본이 glob_samples.walk에 없음"
                )));
            }
        }
        for part in &self.names.backup_contains {
            let low = part.to_ascii_lowercase();
            if !walk_low.iter().any(|w| w.contains(&low)) {
                return Err(ContractError::Validation(format!(
                    "names.backup_contains의 '{part}'에 맞는 견본이 glob_samples.walk에 없음"
                )));
            }
        }
        let suffix_not_low: BTreeSet<String> = self
            .names
            .suffix_not
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        for suf in &self.names.suffix {
            let low = suf.to_ascii_lowercase();
            let hit = walk_low.iter().any(|w| {
                w.len() > low.len()
                    && w.ends_with(&low)
                    && !(low == ".env" && (w.starts_with('.') || suffix_not_low.contains(w)))
            });
            if !hit {
                return Err(ContractError::Validation(format!(
                    "names.suffix의 '{suf}'에 맞는 견본이 glob_samples.walk에 없음"
                )));
            }
        }
        Ok(())
    }
}

pub fn parse_secrets_policy(json: &str) -> Result<SecretsPolicy, ContractError> {
    let policy: SecretsPolicy =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    policy.validate()?;
    Ok(policy)
}
