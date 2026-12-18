use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const SCHEMA_PREFIX: &str = "bee.result/";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BeeResultError {
    #[error("bee result is not valid JSON of the expected shape: {0}")]
    Malformed(String),
    #[error("unknown bee result schema: {0}")]
    UnknownSchema(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersion {
    pub major: u32,
    pub minor: u32,
}

impl SchemaVersion {
    pub fn parse(schema: &str) -> Option<Self> {
        let rest = schema.strip_prefix(SCHEMA_PREFIX)?;
        let rest = rest.strip_prefix('v').unwrap_or(rest);
        let (major, minor) = match rest.split_once('.') {
            Some((major, minor)) => (major, minor),
            None => (rest, "0"),
        };
        Some(Self {
            major: major.parse().ok()?,
            minor: minor.parse().ok()?,
        })
    }

    pub fn is_supported(self) -> bool {
        self.major == 1
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Revision {
    Git {
        sha: String,
    },
    Artifact {},
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pass,
    Fail,
    NotApplicable,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    Runner,
    Ci,
    Reviewer,
    SelfReported,
    #[serde(other)]
    Other,
}

impl EvidenceSource {
    fn is_trusted(self) -> bool {
        matches!(self, Self::Runner | Self::Ci | Self::Reviewer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct EvidenceRef {
    #[serde(default)]
    pub source: Option<EvidenceSource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CriterionResult {
    pub criterion_id: String,
    pub outcome: Outcome,
    #[serde(default)]
    pub evidence_ref: Option<EvidenceRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiConclusion {
    Success,
    Failure,
    Cancelled,
    Missing,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Ci {
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub conclusion: Option<CiConclusion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Claim {
    Verified,
    Unverified,
    Rejected,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BeeResult {
    pub schema: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub revision: Option<Revision>,
    #[serde(default)]
    pub verification: Option<Claim>,
    #[serde(default)]
    pub criteria: Vec<CriterionResult>,
    #[serde(default)]
    pub ci: Option<Ci>,
}

impl BeeResult {
    pub fn schema_version(&self) -> Option<SchemaVersion> {
        SchemaVersion::parse(&self.schema)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expectation {
    pub project: String,
    pub request_id: String,
    pub expected_revision: Option<String>,
    pub required_criteria: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    UnknownSchema,
    ProjectMismatch,
    RequestMismatch,
    MissingCriterion(String),
    CriterionFailed(String),
    CriterionNotPassed(String),
    SelfReported(String),
    MissingEvidence(String),
    ShaMismatch {
        expected: String,
        got: Option<String>,
    },
    CiNotSuccess,
    CiFailed,
    ClaimMismatch {
        claimed: Claim,
        derived: Claim,
    },
}

impl Reason {
    fn is_rejecting(&self) -> bool {
        matches!(self, Self::CriterionFailed(_) | Self::CiFailed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", content = "reasons", rename_all = "snake_case")]
pub enum Verdict {
    Verified,
    Unverified(Vec<Reason>),
    Rejected(Vec<Reason>),
}

impl Verdict {
    pub fn claim(&self) -> Claim {
        match self {
            Self::Verified => Claim::Verified,
            Self::Unverified(_) => Claim::Unverified,
            Self::Rejected(_) => Claim::Rejected,
        }
    }

    pub fn reasons(&self) -> &[Reason] {
        match self {
            Self::Verified => &[],
            Self::Unverified(reasons) | Self::Rejected(reasons) => reasons,
        }
    }
}

pub fn parse_value(raw: &str) -> Result<BeeResult, BeeResultError> {
    let result = parse_any(raw)?;
    match result.schema_version() {
        Some(version) if version.is_supported() => Ok(result),
        _ => Err(BeeResultError::UnknownSchema(result.schema)),
    }
}

fn parse_any(raw: &str) -> Result<BeeResult, BeeResultError> {
    serde_json::from_str(raw).map_err(|err| BeeResultError::Malformed(err.to_string()))
}

pub fn evaluate_raw(raw: &str, exp: &Expectation) -> Result<Verdict, BeeResultError> {
    parse_any(raw).map(|result| evaluate(&result, exp))
}

pub fn evaluate(result: &BeeResult, exp: &Expectation) -> Verdict {
    let supported = result
        .schema_version()
        .is_some_and(SchemaVersion::is_supported);
    let reasons = if supported {
        collect_reasons(result, exp)
    } else {
        vec![Reason::UnknownSchema]
    };
    let derived = if reasons.is_empty() {
        Claim::Verified
    } else if reasons.iter().any(Reason::is_rejecting) {
        Claim::Rejected
    } else {
        Claim::Unverified
    };
    let mut reasons = reasons;
    if derived != Claim::Verified {
        if let Some(claimed) = result.verification {
            if claimed != derived {
                reasons.push(Reason::ClaimMismatch { claimed, derived });
            }
        }
    }
    match derived {
        Claim::Verified => Verdict::Verified,
        Claim::Rejected => Verdict::Rejected(reasons),
        _ => Verdict::Unverified(reasons),
    }
}

fn collect_reasons(result: &BeeResult, exp: &Expectation) -> Vec<Reason> {
    let mut reasons = Vec::new();
    if result.project != exp.project {
        reasons.push(Reason::ProjectMismatch);
    }
    if result.request_id != exp.request_id {
        reasons.push(Reason::RequestMismatch);
    }
    for id in &exp.required_criteria {
        criterion_reasons(result, id, &mut reasons);
    }
    if let Some(expected) = &exp.expected_revision {
        let got = match &result.revision {
            Some(Revision::Git { sha }) => Some(sha.clone()),
            _ => None,
        };
        if got.as_deref() != Some(expected.as_str()) {
            reasons.push(Reason::ShaMismatch {
                expected: expected.clone(),
                got,
            });
        }
    }
    if let Some(ci) = result.ci.as_ref().filter(|ci| ci.required) {
        match ci.conclusion {
            Some(CiConclusion::Success) => {}
            Some(CiConclusion::Failure | CiConclusion::Cancelled) => reasons.push(Reason::CiFailed),
            _ => reasons.push(Reason::CiNotSuccess),
        }
    }
    reasons
}

fn criterion_reasons(result: &BeeResult, id: &str, reasons: &mut Vec<Reason>) {
    let mut seen = false;
    for entry in result.criteria.iter().filter(|c| c.criterion_id == id) {
        seen = true;
        match entry.outcome {
            Outcome::Fail => reasons.push(Reason::CriterionFailed(id.to_string())),
            Outcome::Pass => match entry.evidence_ref.as_ref().and_then(|e| e.source) {
                Some(EvidenceSource::SelfReported) => {
                    reasons.push(Reason::SelfReported(id.to_string()));
                }
                Some(source) if source.is_trusted() => {}
                _ => reasons.push(Reason::MissingEvidence(id.to_string())),
            },
            Outcome::NotApplicable | Outcome::Unknown => {
                reasons.push(Reason::CriterionNotPassed(id.to_string()));
            }
        }
    }
    if !seen {
        reasons.push(Reason::MissingCriterion(id.to_string()));
    }
}

fn canonicalize(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> =
                map.into_iter().map(|(k, v)| (k, canonicalize(v))).collect();
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonicalize).collect()),
        other => other,
    }
}

pub fn content_digest(raw_json: &str) -> String {
    let bytes = match serde_json::from_str::<Value>(raw_json) {
        Ok(value) => canonicalize(value).to_string().into_bytes(),
        Err(_) => raw_json.as_bytes().to_vec(),
    };
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}
