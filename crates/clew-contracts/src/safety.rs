use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    validate_non_empty, validate_non_empty_items, validate_option_list, validate_program_names,
    ContractError, RuleVerdict, SafetyMode, Shell, Verdict, BUILTIN_RULE_IDS,
};

/// `policy/safety.json`의 파괴 명령 판정 정책 정본 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SafetyPolicy {
    /// 정책 데이터 형식 버전 (`1`).
    pub version: u32,
    /// 프로필에 설정이 없거나 읽기에 실패했을 때 쓰는 기본 동작 모드 (명세 3.13절).
    pub default_mode: SafetyMode,
    /// 명령 길이 · 중첩 깊이 · 변수 확장 크기 한도.
    pub limits: SafetyLimits,
    /// 따옴표 불균형 · 인코딩된 명령 · 동적 프로그램 이름에 대한 판정.
    pub uncertain: UncertainPolicy,
    /// 안쪽 명령 앞에서 벗겨 내는 접두 명령 목록.
    pub prefixes: Vec<PrefixSpec>,
    /// 인자로 받은 안쪽 명령 문자열을 다시 판정하는 래퍼 목록.
    pub wrappers: Vec<WrapperSpec>,
    /// 파괴 규칙이 참조하는 프로그램별 구문 해석 규칙 표.
    pub programs: BTreeMap<String, ProgramSpec>,
    /// `verdict: "by_target"`일 때 삭제 대상 분류별로 적용할 판정 표.
    pub target_verdicts: TargetVerdicts,
    /// 파괴 명령 매칭 규칙 목록.
    pub destructive: Vec<DestructiveRule>,
}

/// 판정 엔진의 입력 크기 및 중첩 한도 (명세 3.4 · 3.7 · 4.3절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SafetyLimits {
    /// 허용하는 최대 명령 바이트 수 (초과 시 `over_limit`으로 판정).
    pub max_command_bytes: usize,
    /// 허용하는 최대 래퍼 · 치환 중첩 깊이 (초과 시 `over_limit`으로 판정).
    pub max_depth: usize,
    /// 변수를 편 결과의 최대 바이트 수 (초과 시 dynamic으로 전환).
    pub max_value_bytes: usize,
    /// 크기 또는 깊이 한도를 넘었을 때 돌려줄 판정 (`allow` 불가).
    pub over_limit: Verdict,
}

/// 구문을 확정할 수 없는 입력에 대한 판정 규칙 (명세 3.4 · 3.7 · 4.3절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UncertainPolicy {
    /// 따옴표 짝이 맞지 않을 때의 판정 (`allow` 불가).
    pub unbalanced_quote: Verdict,
    /// `encoded_opt`로 인코딩된 명령을 만났을 때의 판정 (`allow` 불가).
    pub encoded_command: Verdict,
    /// 프로그램 이름 자리가 변수일 때의 판정.
    pub dynamic_program: Verdict,
}

/// 안쪽 명령 앞에 붙는 접두 명령(`sudo`, `env`, `timeout` 등) 규칙 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefixSpec {
    /// 매칭할 접두 명령 이름 목록.
    pub names: Vec<String>,
    /// 이 규칙을 적용할 셸 목록 (비어 있으면 모든 셸에 적용).
    #[serde(default)]
    pub shell: Vec<Shell>,
    /// 다음 토큰(또는 `=` 뒤)을 값으로 먹는 옵션 목록.
    #[serde(default)]
    pub value_opts: Vec<String>,
    /// 값과 남은 위치 인자를 이어 붙여 안쪽 명령으로도 판정하는 옵션 목록 (`env -S`, `flock -c`).
    #[serde(default)]
    pub payload_opt: Vec<String>,
    /// 안쪽 명령 앞의 `이름=값` 대입 토큰을 건너뛸지 여부.
    #[serde(default)]
    pub assignments: bool,
    /// 안쪽 명령 앞에 오는 위치 인자의 개수 (`timeout 5 <명령>` 등).
    #[serde(default)]
    pub skip_operands: usize,
    /// 짧은 옵션을 한 토큰으로 묶어 쓸 수 있는지 여부.
    #[serde(default)]
    pub bundle: bool,
    /// 옵션이 `/`로 시작하며 붙여 쓴 것도 나누는지 여부.
    #[serde(default)]
    pub slash: bool,
    /// 남은 인자를 공백으로 이은 글도 셸 문자열로 판정할지 여부 (`watch`).
    #[serde(default)]
    pub rest: bool,
    /// 있으면 안쪽 명령을 실행하지 않는 조회로 보아 `allow`로 끝내는 옵션 목록 (`command -v`).
    #[serde(default)]
    pub stop_if: Vec<String>,
}

/// 안쪽 명령 문자열을 재귀 판정하는 셸 · 실행 래퍼 규칙 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrapperSpec {
    /// 매칭할 래퍼 프로그램 이름 목록.
    pub names: Vec<String>,
    /// 값(`rest`면 뒤의 모두)이 안쪽 명령이 되는 옵션 목록 (`-c`, `/c` 등).
    #[serde(default)]
    pub payload_opt: Vec<String>,
    /// 있으면 `uncertain.encoded_command`로 판정하는 인코딩 명령 옵션 목록.
    #[serde(default)]
    pub encoded_opt: Vec<String>,
    /// 다음 토큰(또는 `=` 뒤)을 값으로 먹는 옵션 목록.
    #[serde(default)]
    pub value_opts: Vec<String>,
    /// 짧은 옵션을 한 토큰으로 묶어 쓸 수 있는지 여부.
    #[serde(default)]
    pub bundle: bool,
    /// 옵션이 `/`로 시작하며 붙여 쓴 것도 나누는지 여부.
    #[serde(default)]
    pub slash: bool,
    /// `payload_opt` 뒤의 남은 토큰 모두를 안쪽 명령으로 볼지 여부.
    #[serde(default)]
    pub rest: bool,
    /// 안쪽 명령 앞에 오는 위치 인자의 개수 (`ssh <호스트> <명령>` 등; 하위 명령은 세지 않음).
    #[serde(default)]
    pub skip_operands: usize,
    /// `payload_opt`가 값을 먹지 않는 표시이고, 옵션이 끝난 뒤의 첫 위치 인자가 안쪽 명령인지 여부 (`bash -ce '…'`).
    #[serde(default)]
    pub payload_operand: bool,
    /// 안쪽 명령에서 `cwd`와 작업 폴더를 잃은 것으로 볼지 여부 (`ssh`, `docker`).
    #[serde(default)]
    pub clear_cwd: bool,
    /// 비어 있지 않으면 첫 위치 인자가 이 목록 중 하나일 때만 래퍼로 보는 하위 명령 목록.
    #[serde(default)]
    pub subcommands: Vec<String>,
    /// 안쪽 명령을 해석할 때 쓸 셸 종류 (없으면 바깥 셸과 같다).
    #[serde(default)]
    pub shell: Option<Shell>,
    /// `payload_opt`가 없을 때 `skip_operands` 뒤의 위치 인자 모두를 안쪽 명령으로 볼지 여부.
    #[serde(default)]
    pub bare_payload: bool,
    /// 있으면 안쪽 명령이 없는 것으로 보는 옵션 목록 (`powershell -File`).
    #[serde(default)]
    pub stop_if: Vec<String>,
}

/// 파괴 규칙의 대상이 되는 프로그램의 옵션 · 인자 해석 규칙 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramSpec {
    /// 매칭할 프로그램 이름 목록.
    pub names: Vec<String>,
    /// 이 프로그램을 매칭할 셸 목록 (비어 있으면 모든 셸에 적용).
    #[serde(default)]
    pub shell: Vec<Shell>,
    /// 짧은 옵션을 한 토큰으로 묶어 쓸 수 있는지 여부.
    #[serde(default)]
    pub bundle: bool,
    /// 옵션이 `/`로 시작하며 붙여 쓴 것도 나누는지 여부.
    #[serde(default)]
    pub slash: bool,
    /// 다음 토큰(또는 `=` 뒤)을 값으로 먹는 옵션 목록.
    #[serde(default)]
    pub value_opts: Vec<String>,
    /// 그 값을 삭제 대상으로 보는 옵션 목록 (`Remove-Item -Path` 등).
    #[serde(default)]
    pub operand_opts: Vec<String>,
    /// 파이프로 들어온 입력을 삭제 대상으로 볼지 여부.
    #[serde(default)]
    pub pipe_operand: bool,
    /// 바깥의 `shell` · `bundle` · `slash`를 물려받는 하위 명령별 규칙 표.
    #[serde(default)]
    pub sub: BTreeMap<String, SubProgramSpec>,
}

/// 프로그램 하위 명령의 추가 값 옵션 규칙 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubProgramSpec {
    /// 하위 명령에서 다음 토큰(또는 `=` 뒤)을 값으로 먹는 옵션 목록.
    #[serde(default)]
    pub value_opts: Vec<String>,
}

/// 삭제 대상 분류 9종 (명세 3.4절).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetClass {
    DynamicWide,
    Dynamic,
    Root,
    Home,
    WorkdirSelf,
    Temp,
    Inside,
    Shallow,
    Outside,
}

/// 삭제 대상 분류 9종 각각에 대응하는 판정 등급 표 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetVerdicts {
    /// `/`, 드라이브 루트, 그 바로 아래 `*`의 판정.
    pub root: Verdict,
    /// 홈 폴더 자신과 `~/*`의 판정.
    pub home: Verdict,
    /// 작업 폴더 자신과 그 상위(`.`, `..`, `*`, `./*`, `.*`)의 판정.
    pub workdir_self: Verdict,
    /// 2단계 이하 절대 경로, 홈 바로 아래 1단계, 임시 폴더 자신과 전체 `*`의 판정.
    pub shallow: Verdict,
    /// 값이 비거나 짧으면 넓은 곳이 되는 동적 경로(`/$DIR`, `$X/*`, `cwd` 상실 뒤 `*` 등)의 판정.
    pub dynamic_wide: Verdict,
    /// 그 밖의 작업 폴더 밖 절대 경로의 판정.
    pub outside: Verdict,
    /// 그 밖에 풀 수 없는 변수 · 치환 · 파이프 입력이 든 경로의 판정.
    pub dynamic: Verdict,
    /// OS 임시 폴더 아래 경로(임시 폴더 자신과 전체 `*` 제외)의 판정.
    pub temp: Verdict,
    /// 작업 폴더 아래 경로(작업 폴더가 루트 · 홈 · 홈 상위일 때 제외)의 판정.
    pub inside: Verdict,
}

impl TargetVerdicts {
    pub const fn verdict_for(&self, class: TargetClass) -> Verdict {
        match class {
            TargetClass::Root => self.root,
            TargetClass::Home => self.home,
            TargetClass::WorkdirSelf => self.workdir_self,
            TargetClass::Shallow => self.shallow,
            TargetClass::DynamicWide => self.dynamic_wide,
            TargetClass::Outside => self.outside,
            TargetClass::Dynamic => self.dynamic,
            TargetClass::Temp => self.temp,
            TargetClass::Inside => self.inside,
        }
    }
}

/// 단일 파괴 명령 매칭 규칙 (명세 3.4절).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DestructiveRule {
    /// 규칙의 고유 식별자.
    pub id: String,
    /// `programs`에 등록된 대상 프로그램 키.
    pub program: String,
    /// 대상 프로그램의 `sub`에 등록된 하위 명령 이름.
    #[serde(default)]
    pub subcommand: Option<String>,
    /// 바깥은 AND, 안쪽은 OR로 묶는 필수 플래그 조건.
    #[serde(default)]
    pub flags_all: Vec<Vec<String>>,
    /// 하나라도 있으면 이 규칙이 걸리지 않게 하는 제외 플래그 목록.
    #[serde(default)]
    pub flags_none: Vec<String>,
    /// 위치 인자가 이 접두어로 시작하면 걸리는 조건 (`git push +main`의 `"+"` 등).
    #[serde(default)]
    pub operand_prefix: Option<String>,
    /// 규칙이 걸렸을 때의 판정 (`by_target`이면 삭제 대상별로 `target_verdicts`를 적용).
    pub verdict: RuleVerdict,
    /// 훅과 `clew-sh`가 함께 출력하는 한국어 안내 문구 한 줄.
    pub message: String,
}

impl SafetyPolicy {
    pub fn validate(&self) -> Result<(), ContractError> {
        if self.version != 1 {
            return Err(ContractError::Validation(format!(
                "지원하지 않는 safety.json version: {}",
                self.version
            )));
        }
        if self.limits.max_command_bytes == 0
            || self.limits.max_depth == 0
            || self.limits.max_value_bytes == 0
        {
            return Err(ContractError::Validation(
                "safety.json limits는 모두 1 이상이어야 함".to_string(),
            ));
        }
        if self.limits.over_limit == Verdict::Allow {
            return Err(ContractError::Validation(
                "safety.json limits.over_limit은 allow일 수 없음".to_string(),
            ));
        }
        if self.uncertain.unbalanced_quote == Verdict::Allow {
            return Err(ContractError::Validation(
                "safety.json uncertain.unbalanced_quote는 allow일 수 없음".to_string(),
            ));
        }
        if self.uncertain.encoded_command == Verdict::Allow {
            return Err(ContractError::Validation(
                "safety.json uncertain.encoded_command는 allow일 수 없음".to_string(),
            ));
        }

        // 목록이 비면 `sudo rm …`과 `bash -c …`의 안쪽을 보지 못한 채 통과시킨다.
        if self.prefixes.is_empty() || self.wrappers.is_empty() {
            return Err(ContractError::Validation(
                "safety.json의 prefixes와 wrappers는 비어 있을 수 없음".to_string(),
            ));
        }
        for prefix in &self.prefixes {
            validate_program_names("prefixes.names", &prefix.names)?;
            validate_option_list("prefixes.value_opts", &prefix.value_opts)?;
            validate_option_list("prefixes.payload_opt", &prefix.payload_opt)?;
            validate_option_list("prefixes.stop_if", &prefix.stop_if)?;
        }

        for wrapper in &self.wrappers {
            validate_program_names("wrappers.names", &wrapper.names)?;
            validate_non_empty_items("wrappers.subcommands", &wrapper.subcommands)?;
            validate_option_list("wrappers.payload_opt", &wrapper.payload_opt)?;
            validate_option_list("wrappers.encoded_opt", &wrapper.encoded_opt)?;
            validate_option_list("wrappers.value_opts", &wrapper.value_opts)?;
            validate_option_list("wrappers.stop_if", &wrapper.stop_if)?;
            if wrapper.payload_operand
                && (wrapper.payload_opt.is_empty()
                    || !wrapper.bundle
                    || wrapper.slash
                    || wrapper.rest
                    || wrapper.bare_payload)
            {
                return Err(ContractError::Validation(format!(
                    "wrappers.{}의 payload_operand는 payload_opt · bundle과 함께 쓰고 slash · rest · bare_payload와는 함께 쓸 수 없음",
                    wrapper.names[0]
                )));
            }
        }

        for (prog_id, prog) in &self.programs {
            validate_non_empty("programs 키", prog_id)?;
            validate_program_names(&format!("programs.{prog_id}.names"), &prog.names)?;
            validate_option_list(&format!("programs.{prog_id}.value_opts"), &prog.value_opts)?;
            validate_option_list(
                &format!("programs.{prog_id}.operand_opts"),
                &prog.operand_opts,
            )?;
            for (sub_name, sub_spec) in &prog.sub {
                validate_non_empty(&format!("programs.{prog_id}.sub 키"), sub_name)?;
                validate_option_list(
                    &format!("programs.{prog_id}.sub.{sub_name}.value_opts"),
                    &sub_spec.value_opts,
                )?;
            }
        }

        if self.destructive.is_empty() {
            return Err(ContractError::Validation(
                "safety.json의 destructive가 비어 있음".to_string(),
            ));
        }

        let reserved: BTreeSet<&str> = BUILTIN_RULE_IDS.iter().copied().collect();
        let mut seen_ids = BTreeSet::new();
        for rule in &self.destructive {
            validate_non_empty("destructive.id", &rule.id)?;
            if reserved.contains(rule.id.as_str()) {
                return Err(ContractError::Validation(format!(
                    "예약된 규칙 id와 충돌함: {}",
                    rule.id
                )));
            }
            if !seen_ids.insert(rule.id.as_str()) {
                return Err(ContractError::Validation(format!(
                    "safety.json에 중복된 규칙 id: {}",
                    rule.id
                )));
            }
            let Some(prog) = self.programs.get(&rule.program) else {
                return Err(ContractError::Validation(format!(
                    "규칙 {}의 program '{}'이 programs에 없음",
                    rule.id, rule.program
                )));
            };
            if let Some(sub) = &rule.subcommand {
                validate_non_empty(&format!("규칙 {}의 subcommand", rule.id), sub)?;
                if !prog.sub.contains_key(sub) {
                    return Err(ContractError::Validation(format!(
                        "규칙 {}의 subcommand '{}'가 programs.{}.sub에 없음",
                        rule.id, sub, rule.program
                    )));
                }
            }
            if rule.message.trim().is_empty() {
                return Err(ContractError::Validation(format!(
                    "규칙 {}의 message가 비어 있음",
                    rule.id
                )));
            }
            if let Some(prefix) = &rule.operand_prefix {
                validate_non_empty(&format!("규칙 {}의 operand_prefix", rule.id), prefix)?;
            }
            if rule.subcommand.is_none()
                && rule.flags_all.is_empty()
                && rule.operand_prefix.is_none()
            {
                return Err(ContractError::Validation(format!(
                    "규칙 {}에 매칭 조건(subcommand, flags_all 또는 operand_prefix)이 없음",
                    rule.id
                )));
            }
            for group in &rule.flags_all {
                if group.is_empty() {
                    return Err(ContractError::Validation(format!(
                        "규칙 {}의 flags_all 안에 빈 OR 배열이 있음",
                        rule.id
                    )));
                }
                validate_option_list(&format!("규칙 {}의 flags_all", rule.id), group)?;
            }
            validate_option_list(&format!("규칙 {}의 flags_none", rule.id), &rule.flags_none)?;
        }
        Ok(())
    }
}

pub fn parse_safety_policy(json: &str) -> Result<SafetyPolicy, ContractError> {
    let policy: SafetyPolicy =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    policy.validate()?;
    Ok(policy)
}
