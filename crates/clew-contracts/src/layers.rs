use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ContractError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayersSpec {
    pub version: u32,
    pub crates: BTreeMap<String, CrateLayer>,
    pub domain_base: Vec<String>,
    pub domains: BTreeMap<String, Vec<String>>,
    pub binaries: BTreeMap<String, BinaryRule>,
    pub tools: BTreeMap<String, ToolRule>,
    pub external_groups: BTreeMap<String, Vec<String>>,
    pub exceptions: Vec<LayerException>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrateLayer {
    pub layer: u8,
    pub uses: Vec<String>,
    #[serde(rename = "unsafe", default)]
    pub allow_unsafe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllowCrates {
    All,
    List(Vec<String>),
}

impl Serialize for AllowCrates {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::All => serializer.serialize_str("*"),
            Self::List(items) => items.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for AllowCrates {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct AllowVisitor;

        impl<'de> Visitor<'de> for AllowVisitor {
            type Value = AllowCrates;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("\"*\" 또는 크레이트 이름 배열")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                if v == "*" {
                    Ok(AllowCrates::All)
                } else {
                    Err(E::custom(format!("알 수 없는 allow 문자열: {v}")))
                }
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut list = Vec::new();
                while let Some(item) = seq.next_element::<String>()? {
                    list.push(item);
                }
                Ok(AllowCrates::List(list))
            }
        }

        deserializer.deserialize_any(AllowVisitor)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BinaryRule {
    pub path: String,
    pub allow: AllowCrates,
    pub deny_external: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolRule {
    pub allow: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerException {
    #[serde(rename = "where")]
    pub location: String,
    pub rule: String,
    pub reason: String,
}

impl LayersSpec {
    pub fn is_library_crate(&self, name: &str) -> bool {
        self.crates.contains_key(name) || self.domains.contains_key(name)
    }

    pub fn is_known_package(&self, name: &str) -> bool {
        self.is_library_crate(name)
            || self.binaries.contains_key(name)
            || self.tools.contains_key(name)
    }

    /// 주어진 패키지에서 직접 의존이 허용된 내부 크레이트 집합을 돌려준다.
    pub fn allowed_internal_deps(&self, pkg: &str) -> Option<BTreeSet<&str>> {
        if let Some(info) = self.crates.get(pkg) {
            return Some(info.uses.iter().map(String::as_str).collect());
        }
        if let Some(dom_uses) = self.domains.get(pkg) {
            let mut set: BTreeSet<&str> = self.domain_base.iter().map(String::as_str).collect();
            set.extend(dom_uses.iter().map(String::as_str));
            return Some(set);
        }
        if let Some(bin) = self.binaries.get(pkg) {
            return Some(match &bin.allow {
                AllowCrates::All => self
                    .crates
                    .keys()
                    .chain(self.domains.keys())
                    .map(String::as_str)
                    .collect(),
                AllowCrates::List(list) => list.iter().map(String::as_str).collect(),
            });
        }
        if let Some(tool) = self.tools.get(pkg) {
            return Some(tool.allow.iter().map(String::as_str).collect());
        }
        None
    }

    pub fn validate(&self) -> Result<(), ContractError> {
        if self.version != 1 {
            return Err(ContractError::Validation(format!(
                "지원하지 않는 layers.json version: {}",
                self.version
            )));
        }
        let mut all_names = BTreeSet::new();
        for name in self
            .crates
            .keys()
            .chain(self.domains.keys())
            .chain(self.binaries.keys())
            .chain(self.tools.keys())
        {
            if !all_names.insert(name.as_str()) {
                return Err(ContractError::Validation(format!(
                    "layers.json에 중복된 패키지 이름: {name}"
                )));
            }
        }
        for (name, info) in &self.crates {
            if info.layer > 1 {
                return Err(ContractError::Validation(format!(
                    "crates 구역의 {name}은 L0 또는 L1이어야 함: {}",
                    info.layer
                )));
            }
            for dep in &info.uses {
                let Some(target) = self.crates.get(dep) else {
                    return Err(ContractError::Validation(format!(
                        "{name}의 의존 {dep}이 crates 목록에 없음"
                    )));
                };
                if dep == name || target.layer > info.layer {
                    return Err(ContractError::Validation(format!(
                        "{name} -> {dep} 계층 위반"
                    )));
                }
            }
        }
        for base in &self.domain_base {
            if !self.crates.contains_key(base) {
                return Err(ContractError::Validation(format!(
                    "domain_base의 {base}가 crates 목록에 없음"
                )));
            }
            // P-02: 도메인 크레이트는 clew-consent에 의존하지 않는다.
            if base == "clew-consent" {
                return Err(ContractError::Validation(
                    "domain_base에 clew-consent를 넣을 수 없음 (P-02)".to_string(),
                ));
            }
        }
        for (dom, deps) in &self.domains {
            for dep in deps {
                if dep == dom || !self.domains.contains_key(dep) {
                    return Err(ContractError::Validation(format!(
                        "도메인 {dom}의 의존 {dep}이 domains 목록에 없음"
                    )));
                }
            }
        }
        for (bin_name, bin) in &self.binaries {
            if let AllowCrates::List(list) = &bin.allow {
                for dep in list {
                    if !self.is_library_crate(dep) {
                        return Err(ContractError::Validation(format!(
                            "실행 파일 {bin_name}의 allow {dep}이 크레이트 목록에 없음"
                        )));
                    }
                }
            }
            for group in &bin.deny_external {
                if !self.external_groups.contains_key(group) {
                    return Err(ContractError::Validation(format!(
                        "실행 파일 {bin_name}의 deny_external 그룹 {group}이 정의되지 않음"
                    )));
                }
            }
        }
        for (tool_name, tool) in &self.tools {
            for dep in &tool.allow {
                if !self.is_library_crate(dep) {
                    return Err(ContractError::Validation(format!(
                        "도구 {tool_name}의 allow {dep}이 크레이트 목록에 없음"
                    )));
                }
            }
        }
        Ok(())
    }
}

pub fn parse_layers(json: &str) -> Result<LayersSpec, ContractError> {
    let spec: LayersSpec =
        serde_json::from_str(json).map_err(|e| ContractError::Json(e.to_string()))?;
    spec.validate()?;
    Ok(spec)
}
