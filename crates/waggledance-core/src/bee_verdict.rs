use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const VERDICT_PREFIX: &str = "bee-verdict/";
pub const REQUEST_SCHEMA: &str = "bee-verify-request/1";
pub const DEFAULT_CI_CHECKS: [&str; 2] = ["CI", "Windows"];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerdictError {
    #[error("bee verdict is not valid JSON of the expected shape: {0}")]
    Malformed(String),
    #[error("unknown bee verdict schema: {0}")]
    UnknownSchema(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersion {
    pub major: u32,
    pub minor: u32,
}

impl SchemaVersion {
    pub fn parse(schema: &str) -> Option<Self> {
        let rest = schema.strip_prefix(VERDICT_PREFIX)?;
        let rest = rest.strip_prefix('v').unwrap_or(rest);
        let (major, minor) = rest.split_once('.').unwrap_or((rest, "0"));
        Some(Self {
            major: major.parse().ok()?,
            minor: minor.parse().ok()?,
        })
    }

    pub fn is_supported(self) -> bool {
        self.major == 1
    }
}

pub fn is_verdict_schema(schema: &str) -> bool {
    schema.starts_with(VERDICT_PREFIX)
}

fn default_true() -> bool {
    true
}

fn null_as_empty<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

fn default_checks() -> Vec<String> {
    DEFAULT_CI_CHECKS.iter().map(|c| (*c).to_string()).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestCriterion {
    pub criterion_id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub scope: Vec<String>,
    #[serde(default)]
    pub evidence_kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestCi {
    #[serde(default)]
    pub required: bool,
    #[serde(default = "default_checks")]
    pub checks: Vec<String>,
}

impl Default for RequestCi {
    fn default() -> Self {
        Self {
            required: false,
            checks: default_checks(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub schema: String,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub event_id: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub goal_id: String,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub expected_revision: Option<String>,
    #[serde(default)]
    pub criteria: Vec<RequestCriterion>,
    #[serde(default)]
    pub ci: RequestCi,
    #[serde(default)]
    pub budget: Value,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub issued_at: String,
}

impl Request {
    pub fn from_json(raw: &str) -> Result<Self, VerdictError> {
        serde_json::from_str(raw).map_err(|err| VerdictError::Malformed(err.to_string()))
    }

    pub fn required_ids(&self) -> impl Iterator<Item = &str> {
        self.criteria
            .iter()
            .filter(|c| c.required)
            .map(|c| c.criterion_id.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verification {
    Verified,
    Unverified,
    Rejected,
    #[serde(other)]
    Unknown,
}

impl Verification {
    fn rank(self) -> u8 {
        match self {
            Self::Verified => 0,
            Self::Unverified | Self::Unknown => 1,
            Self::Rejected => 2,
        }
    }

    pub fn settle(self) -> Self {
        match self {
            Self::Unknown => Self::Unverified,
            other => other,
        }
    }

    pub fn stricter(self, other: Self) -> Self {
        if other.rank() > self.rank() {
            other.settle()
        } else {
            self.settle()
        }
    }

    pub fn as_str(self) -> &'static str {
        match self.settle() {
            Self::Verified => "verified",
            Self::Rejected => "rejected",
            _ => "unverified",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Finished,
    Running,
    Failed,
    Cancelled,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pass,
    Fail,
    Missing,
    Stale,
    NotApplicable,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Executor {
    #[serde(rename = "bee-test")]
    BeeTest,
    #[serde(rename = "ci:github")]
    CiGithub,
    #[serde(rename = "rerun:isolated-worktree")]
    RerunIsolatedWorktree,
    #[serde(rename = "reviewer")]
    Reviewer,
    #[serde(rename = "self-reported")]
    SelfReported,
    #[serde(rename = "human")]
    Human,
    #[serde(other)]
    Other,
}

impl Executor {
    pub fn is_trusted(self) -> bool {
        matches!(
            self,
            Self::BeeTest | Self::CiGithub | Self::RerunIsolatedWorktree | Self::Reviewer
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Revision {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub sha: Option<String>,
    #[serde(default)]
    pub matches_expected: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TestCounts {
    #[serde(default)]
    pub ran: u64,
    #[serde(default)]
    pub passed: u64,
    #[serde(default)]
    pub failed: u64,
    #[serde(default)]
    pub skipped: u64,
    #[serde(default)]
    pub exit_code: Option<i64>,
}

impl TestCounts {
    fn counts_as_pass(&self) -> bool {
        self.passed > 0 && self.failed == 0 && self.exit_code.unwrap_or(0) == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CriterionVerdict {
    pub criterion_id: String,
    #[serde(default = "default_true")]
    pub required: bool,
    pub outcome: Outcome,
    #[serde(default)]
    pub evidence_ref: Option<String>,
    pub executor: Executor,
    #[serde(default)]
    pub observed_at: Option<String>,
    #[serde(default)]
    pub tests: Option<TestCounts>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceKind {
    PendingHuman,
    Accepted,
    Declined,
    NotRequired,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct AcceptanceScope {
    #[serde(default)]
    pub goal_id: String,
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct VerdictAcceptance {
    pub state: AcceptanceKind,
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub scope: AcceptanceScope,
    #[serde(default)]
    pub confirmation_ref: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Report {
    #[serde(default)]
    pub done: String,
    #[serde(default)]
    pub proof: String,
    #[serde(default)]
    pub left: String,
    #[serde(default)]
    pub r#where: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Verdict {
    pub schema: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub request_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub event_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub project: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub goal_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub task_id: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub profile: String,
    #[serde(default)]
    pub expected_revision: Option<String>,
    #[serde(default)]
    pub revision: Revision,
    #[serde(default)]
    pub run_state: Option<RunState>,
    #[serde(default)]
    pub verification: Option<Verification>,
    #[serde(default)]
    pub acceptance: Option<VerdictAcceptance>,
    #[serde(default)]
    pub criteria: Vec<CriterionVerdict>,
    #[serde(default)]
    pub remaining: Vec<Value>,
    #[serde(default)]
    pub reasons: Vec<Value>,
    #[serde(default)]
    pub report: Report,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub generated_at: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub bee_version: String,
    #[serde(default)]
    pub duplicate: bool,
    #[serde(default)]
    pub stale: bool,
}

pub fn parse_verdict(raw: &str) -> Result<Verdict, VerdictError> {
    let verdict: Verdict =
        serde_json::from_str(raw).map_err(|err| VerdictError::Malformed(err.to_string()))?;
    match SchemaVersion::parse(&verdict.schema) {
        Some(version) if version.is_supported() => Ok(verdict),
        _ => Err(VerdictError::UnknownSchema(verdict.schema)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonCode {
    UnknownSchemaVersion,
    DanglingEvidence,
    EvidenceMissing,
    CiRequirementLowered,
    CriteriaChangedSinceLock,
    IdentityMismatch,
    SelfReported,
    UntrustedExecutor,
    CiFailed,
    CiCancelled,
    CiMissing,
    OpenP1Review,
    WrongRevision,
    StaleResult,
    ClaimMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WdReason {
    pub code: ReasonCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Reason {
    Wd(WdReason),
    Bee(Value),
}

impl Reason {
    pub fn wd(code: ReasonCode, subject: Option<&str>) -> Self {
        Self::Wd(WdReason {
            code,
            subject: subject.map(str::to_string),
        })
    }

    pub fn code(&self) -> Option<ReasonCode> {
        match self {
            Self::Wd(reason) => Some(reason.code),
            Self::Bee(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Derived {
    pub verification: Verification,
    pub reasons: Vec<Reason>,
}

pub fn unknown_schema_derived() -> Derived {
    Derived {
        verification: Verification::Unverified,
        reasons: vec![Reason::wd(ReasonCode::UnknownSchemaVersion, None)],
    }
}

fn identity_mismatches(verdict: &Verdict, request: &Request) -> Vec<&'static str> {
    let mut fields = Vec::new();
    let pairs = [
        ("project", verdict.project == request.project),
        ("goal_id", verdict.goal_id == request.goal_id),
        ("task_id", verdict.task_id == request.task_id),
        ("request_id", verdict.request_id == request.request_id),
        ("event_id", verdict.event_id == request.event_id),
        ("profile", verdict.profile == request.profile),
        (
            "expected_revision",
            verdict.expected_revision == request.expected_revision,
        ),
    ];
    for (name, equal) in pairs {
        if !equal {
            fields.push(name);
        }
    }
    fields
}

pub trait EvidenceResolver {
    fn evidence(&self, evidence_ref: &str, revision: Option<&str>) -> Result<(), String>;
    fn evidence_for(
        &self,
        _check: &str,
        evidence_ref: &str,
        revision: Option<&str>,
    ) -> Result<(), String> {
        self.evidence(evidence_ref, revision)
    }
    fn confirmation(&self, confirmation_ref: &str, scope: &AcceptanceScope) -> Result<(), String>;
}

pub struct RefuseAll;

impl EvidenceResolver for RefuseAll {
    fn evidence(&self, _: &str, _: Option<&str>) -> Result<(), String> {
        Err("no project root to resolve against".into())
    }

    fn confirmation(&self, _: &str, _: &AcceptanceScope) -> Result<(), String> {
        Err("no project root to resolve against".into())
    }
}

pub type CiCheck = Box<dyn Fn(&str, &str, &str) -> Result<(), String>>;

pub struct ProjectResolver {
    pub root: PathBuf,
    pub ci: CiCheck,
}

impl ProjectResolver {
    pub fn new(root: PathBuf, ci: CiCheck) -> Self {
        Self { root, ci }
    }

    fn file_under_root(&self, relative: &str) -> Result<PathBuf, String> {
        let path = Path::new(relative);
        if relative.is_empty()
            || !path
                .components()
                .all(|component| matches!(component, Component::Normal(_)))
        {
            return Err(format!("path {relative:?} is not a plain relative path"));
        }
        let root = self
            .root
            .canonicalize()
            .map_err(|e| format!("project root: {e}"))?;
        let resolved = root
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{relative}: {e}"))?;
        if resolved.starts_with(&root) {
            Ok(resolved)
        } else {
            Err(format!("{relative} resolves outside the project root"))
        }
    }

    fn digest_checked(&self, relative: &str, sha256: &str) -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(self.file_under_root(relative)?)
            .map_err(|e| format!("{relative}: {e}"))?;
        let mut actual = String::with_capacity(64);
        for byte in Sha256::digest(&bytes) {
            let _ = write!(actual, "{byte:02x}");
        }
        if actual.eq_ignore_ascii_case(sha256) {
            Ok(bytes)
        } else {
            Err(format!("{relative} digest is {actual}, not {sha256}"))
        }
    }

    fn test_record(&self, relative: &str, sha: &str, revision: Option<&str>) -> Result<(), String> {
        if revision != Some(sha) {
            return Err(format!("record sha {sha} is not the revision"));
        }
        let bytes = std::fs::read(self.file_under_root(relative)?)
            .map_err(|e| format!("{relative}: {e}"))?;
        let record: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("{relative}: {e}"))?;
        if record["head"].as_str() != Some(sha) {
            return Err(format!("{relative} head is not {sha}"));
        }
        if record["green"].as_bool() != Some(true) {
            return Err(format!("{relative} is not green"));
        }
        let commands = record["commands"].as_array().filter(|c| !c.is_empty());
        let Some(commands) = commands else {
            return Err(format!("{relative} records no commands"));
        };
        if commands.iter().all(|c| c["exit"].as_i64() == Some(0)) {
            Ok(())
        } else {
            Err(format!("{relative} has a command with a non-zero exit"))
        }
    }

    fn confirmation_file(
        &self,
        relative: &str,
        sha256: &str,
        scope: &AcceptanceScope,
    ) -> Result<(), String> {
        let bytes = self.digest_checked(relative, sha256)?;
        let file: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{relative}: {e}"))?;
        let same = file["state"].as_str() == Some("accepted")
            && file["by"].as_str() == Some("human")
            && file["goal_id"].as_str() == Some(scope.goal_id.as_str())
            && file["task_id"].as_str() == Some(scope.task_id.as_str())
            && file["revision"].as_str() == scope.revision.as_deref();
        if same {
            Ok(())
        } else {
            Err(format!(
                "{relative} does not confirm this goal, task and revision"
            ))
        }
    }
}

impl EvidenceResolver for ProjectResolver {
    fn evidence(&self, evidence_ref: &str, revision: Option<&str>) -> Result<(), String> {
        self.evidence_for("", evidence_ref, revision)
    }

    fn evidence_for(
        &self,
        check: &str,
        evidence_ref: &str,
        revision: Option<&str>,
    ) -> Result<(), String> {
        if let Some(rest) = evidence_ref.strip_prefix("bee-test-record:") {
            let (path, sha) = rest.rsplit_once('#').ok_or("record ref has no #<sha>")?;
            return self.test_record(path, sha, revision);
        }
        if let Some(rest) = evidence_ref.strip_prefix("artifact:") {
            let (path, digest) = rest
                .rsplit_once('@')
                .ok_or("artifact ref has no @<sha256>")?;
            return self.digest_checked(path, digest).map(|_| ());
        }
        if let Some(rest) = evidence_ref.strip_prefix("ci:") {
            let (run_id, sha) = rest.split_once('@').ok_or("ci ref has no @<sha>")?;
            if run_id.is_empty() || !run_id.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("ci run id {run_id:?} is not all digits"));
            }
            if revision != Some(sha) {
                return Err(format!("ci sha {sha} is not the revision"));
            }
            return (self.ci)(run_id, sha, check);
        }
        Err(format!("unknown evidence kind in {evidence_ref:?}"))
    }

    fn confirmation(&self, confirmation_ref: &str, scope: &AcceptanceScope) -> Result<(), String> {
        let rest = confirmation_ref
            .strip_prefix("confirmation:")
            .ok_or("confirmation ref is not confirmation:<path>@<sha256>")?;
        let (path, digest) = rest
            .rsplit_once('@')
            .ok_or("confirmation ref has no @<sha256>")?;
        self.confirmation_file(path, digest, scope)
    }
}

fn is_ci_run_ref(reference: &str) -> bool {
    reference.strip_prefix("ci:").is_some_and(|rest| {
        rest.split_once('@')
            .is_some_and(|(run, sha)| !run.is_empty() && !sha.is_empty())
    })
}

fn evidence_is_wellformed(evidence_ref: Option<&str>) -> bool {
    evidence_ref.is_some_and(|r| {
        ["bee-test-record:", "ci:", "artifact:"]
            .iter()
            .any(|prefix| r.strip_prefix(prefix).is_some_and(|rest| !rest.is_empty()))
    })
}

fn is_ci_criterion(entry: &CriterionVerdict, request: &Request) -> bool {
    entry.executor == Executor::CiGithub
        || entry
            .evidence_ref
            .as_deref()
            .is_some_and(|r| r.starts_with("ci:"))
        || request.ci.checks.contains(&entry.criterion_id)
}

fn ci_reasons(
    verdict: &Verdict,
    request: &Request,
    resolver: &dyn EvidenceResolver,
    out: &mut Vec<Reason>,
) {
    let ci: Vec<&CriterionVerdict> = verdict
        .criteria
        .iter()
        .filter(|entry| is_ci_criterion(entry, request))
        .collect();
    if ci.is_empty() {
        out.push(Reason::wd(ReasonCode::CiMissing, None));
        return;
    }
    for entry in ci {
        let id = Some(entry.criterion_id.as_str());
        match entry.outcome {
            Outcome::Pass => match entry.evidence_ref.as_deref().filter(|r| is_ci_run_ref(r)) {
                Some(reference) => unresolved(entry, reference, verdict, resolver, out),
                None => out.push(Reason::wd(ReasonCode::CiMissing, id)),
            },
            Outcome::Fail => {
                let cancelled = entry
                    .reason
                    .as_deref()
                    .is_some_and(|r| r.to_ascii_lowercase().contains("cancel"));
                let code = if cancelled {
                    ReasonCode::CiCancelled
                } else {
                    ReasonCode::CiFailed
                };
                out.push(Reason::wd(code, id));
            }
            _ => out.push(Reason::wd(ReasonCode::CiMissing, id)),
        }
    }
}

fn unresolved(
    entry: &CriterionVerdict,
    reference: &str,
    verdict: &Verdict,
    resolver: &dyn EvidenceResolver,
    out: &mut Vec<Reason>,
) {
    if let Err(why) = resolver.evidence_for(
        &entry.criterion_id,
        reference,
        verdict.revision.sha.as_deref(),
    ) {
        let subject = format!("{}: {why}", entry.criterion_id);
        out.push(Reason::wd(ReasonCode::DanglingEvidence, Some(&subject)));
    }
}

fn criterion_reasons(
    entry: &CriterionVerdict,
    verdict: &Verdict,
    resolver: &dyn EvidenceResolver,
    out: &mut Vec<Reason>,
) {
    let id = Some(entry.criterion_id.as_str());
    match entry.outcome {
        Outcome::Pass => {}
        Outcome::Stale => {
            out.push(Reason::wd(ReasonCode::StaleResult, id));
            return;
        }
        _ => {
            out.push(Reason::wd(ReasonCode::EvidenceMissing, id));
            return;
        }
    }
    match entry.executor {
        Executor::SelfReported => out.push(Reason::wd(ReasonCode::SelfReported, id)),
        executor if !executor.is_trusted() => {
            out.push(Reason::wd(ReasonCode::UntrustedExecutor, id));
        }
        _ => {}
    }
    match entry.evidence_ref.as_deref() {
        Some(reference) if evidence_is_wellformed(Some(reference)) => {
            unresolved(entry, reference, verdict, resolver, out);
        }
        _ => out.push(Reason::wd(ReasonCode::DanglingEvidence, id)),
    }
    if entry.tests.as_ref().is_some_and(|t| !t.counts_as_pass()) {
        out.push(Reason::wd(ReasonCode::EvidenceMissing, id));
    }
}

pub const NO_STORED_REQUEST: &str = "no stored request";

pub fn rederive_without_request(verdict: &Verdict) -> Derived {
    let own = vec![Reason::wd(
        ReasonCode::IdentityMismatch,
        Some(NO_STORED_REQUEST),
    )];
    settle(verdict, own)
}

pub fn rederive(verdict: &Verdict, request: &Request, resolver: &dyn EvidenceResolver) -> Derived {
    let mut own: Vec<Reason> = Vec::new();

    let mismatched = identity_mismatches(verdict, request);
    if !mismatched.is_empty() {
        own.push(Reason::wd(
            ReasonCode::IdentityMismatch,
            Some(&mismatched.join(",")),
        ));
    }

    if let Some(expected) = &request.expected_revision {
        if verdict.revision.sha.as_deref() != Some(expected.as_str()) {
            own.push(Reason::wd(ReasonCode::WrongRevision, None));
        }
    }

    if request.ci.required {
        ci_reasons(verdict, request, resolver, &mut own);
    } else if !request.criteria.iter().any(|c| c.required) {
        own.push(Reason::wd(
            ReasonCode::EvidenceMissing,
            Some("no required criterion"),
        ));
    }

    for required in request.criteria.iter().filter(|c| c.required) {
        let id = required.criterion_id.as_str();
        let entries: Vec<&CriterionVerdict> = verdict
            .criteria
            .iter()
            .filter(|e| e.criterion_id == id)
            .collect();
        if entries.is_empty() {
            own.push(Reason::wd(ReasonCode::EvidenceMissing, Some(id)));
            continue;
        }
        for entry in entries {
            if !entry.required {
                own.push(Reason::wd(ReasonCode::CriteriaChangedSinceLock, Some(id)));
            }
            criterion_reasons(entry, verdict, resolver, &mut own);
        }
    }

    if verdict.stale {
        own.push(Reason::wd(ReasonCode::StaleResult, None));
    }

    settle(verdict, own)
}

fn settle(verdict: &Verdict, own: Vec<Reason>) -> Derived {
    let mut deduped: Vec<Reason> = Vec::new();
    for reason in own {
        if !deduped.contains(&reason) {
            deduped.push(reason);
        }
    }

    let rejecting = deduped
        .iter()
        .any(|r| r.code() == Some(ReasonCode::CiFailed));
    let own_verification = if rejecting {
        Verification::Rejected
    } else if deduped.is_empty() {
        Verification::Verified
    } else {
        Verification::Unverified
    };

    let claimed = verdict.verification.unwrap_or(Verification::Unverified);
    let mut reasons = deduped;
    if claimed.settle() != own_verification {
        reasons.push(Reason::wd(ReasonCode::ClaimMismatch, None));
    }
    reasons.extend(verdict.reasons.iter().cloned().map(Reason::Bee));

    Derived {
        verification: own_verification.stricter(claimed),
        reasons,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptanceState {
    Pending,
    Accepted,
    Declined,
}

impl AcceptanceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Declined => "declined",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HumanDecision {
    Accepted,
    Declined,
}

pub trait HumanDecisions {
    fn decision(&self, scope: &AcceptanceScope) -> Option<HumanDecision>;
}

pub struct NoTrustedSource;

impl HumanDecisions for NoTrustedSource {
    fn decision(&self, _: &AcceptanceScope) -> Option<HumanDecision> {
        None
    }
}

pub fn acceptance_state(
    verdict: &Verdict,
    request: &Request,
    resolver: &dyn EvidenceResolver,
    trusted: &dyn HumanDecisions,
) -> AcceptanceState {
    let Some(acceptance) = &verdict.acceptance else {
        return AcceptanceState::Pending;
    };
    let human = acceptance.by.as_deref() == Some("human");
    match acceptance.state {
        AcceptanceKind::Accepted => {
            let scope = &acceptance.scope;
            let exact = scope.goal_id == request.goal_id
                && scope.task_id == request.task_id
                && scope.revision == request.expected_revision;
            if !exact {
                return AcceptanceState::Pending;
            }
            let decision = trusted.decision(scope);
            if decision == Some(HumanDecision::Declined) {
                return AcceptanceState::Declined;
            }
            let confirmed = acceptance
                .confirmation_ref
                .as_deref()
                .filter(|r| !r.is_empty())
                .is_some_and(|r| resolver.confirmation(r, scope).is_ok());
            if human && confirmed && decision == Some(HumanDecision::Accepted) {
                AcceptanceState::Accepted
            } else {
                AcceptanceState::Pending
            }
        }
        AcceptanceKind::Declined if human => AcceptanceState::Declined,
        _ => AcceptanceState::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn request_json() -> Value {
        json!({
            "schema": "bee-verify-request/1",
            "request_id": "req-1",
            "event_id": "ev-1",
            "project": "waggledance",
            "goal_id": "g-1",
            "task_id": "t-1",
            "profile": "code",
            "expected_revision": SHA,
            "criteria": [
                {"criterion_id": "C1", "text": "unit", "required": true, "scope": [], "evidence_kind": "test"},
                {"criterion_id": "C2", "text": "docs", "required": false, "scope": [], "evidence_kind": "artifact"}
            ],
            "ci": {"required": false, "checks": ["CI", "Windows"]},
            "budget": {},
            "depends_on": [],
            "issued_at": "2026-12-18T00:00:00Z"
        })
    }

    fn verdict_json() -> Value {
        json!({
            "schema": "bee-verdict/1",
            "request_id": "req-1",
            "event_id": "ev-1",
            "project": "waggledance",
            "goal_id": "g-1",
            "task_id": "t-1",
            "profile": "code",
            "expected_revision": SHA,
            "revision": {"kind": "git", "sha": SHA, "matches_expected": true},
            "run_state": "finished",
            "verification": "verified",
            "acceptance": {"state": "pending_human", "by": null, "at": null,
                "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA},
                "confirmation_ref": null},
            "criteria": [{
                "criterion_id": "C1", "required": true, "outcome": "pass",
                "evidence_ref": "bee-test-record:.bee/tests/c1.json#abc",
                "executor": "bee-test", "observed_at": "2026-12-18T00:00:01Z",
                "tests": {"ran": 3, "passed": 3, "failed": 0, "skipped": 0, "exit_code": 0},
                "reason": null
            }],
            "remaining": [],
            "reasons": [],
            "report": {"done": "d", "proof": "p", "left": "l", "where": "w"},
            "generated_at": "2026-12-18T00:00:02Z",
            "bee_version": "2.9.0"
        })
    }

    fn derive(verdict: &Value, request: &Value) -> Derived {
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        let request = Request::from_json(&request.to_string()).unwrap();
        rederive(&verdict, &request, &AcceptAll)
    }

    struct AcceptAll;

    impl EvidenceResolver for AcceptAll {
        fn evidence(&self, _: &str, _: Option<&str>) -> Result<(), String> {
            Ok(())
        }

        fn confirmation(&self, _: &str, _: &AcceptanceScope) -> Result<(), String> {
            Ok(())
        }
    }

    fn codes(derived: &Derived) -> Vec<ReasonCode> {
        derived.reasons.iter().filter_map(Reason::code).collect()
    }

    fn with_ci_required(mut request: Value) -> Value {
        request["ci"]["required"] = json!(true);
        request
    }

    fn ci_criterion(outcome: &str, reason: Option<&str>) -> Value {
        json!({
            "criterion_id": "CI", "required": true, "outcome": outcome,
            "evidence_ref": "ci:123@aaaaaaaa", "executor": "ci:github",
            "observed_at": "2026-12-18T00:00:01Z", "reason": reason
        })
    }

    #[test]
    fn a_clean_verdict_for_the_stored_request_is_verified_with_no_reasons() {
        let derived = derive(&verdict_json(), &request_json());
        assert_eq!(derived.verification, Verification::Verified);
        assert!(derived.reasons.is_empty(), "{:?}", derived.reasons);
    }

    #[test]
    fn unknown_fields_and_minor_versions_parse() {
        let mut verdict = verdict_json();
        verdict["schema"] = json!("bee-verdict/1.4");
        verdict["future_field"] = json!({"x": 1});
        verdict["criteria"][0]["novel"] = json!(true);
        assert!(parse_verdict(&verdict.to_string()).is_ok());
    }

    #[test]
    fn another_major_is_a_typed_unknown_schema_never_a_panic() {
        for schema in [
            "bee-verdict/2",
            "bee-verdict/v2.1",
            "bee-verdict/x",
            "other/1",
        ] {
            let mut verdict = verdict_json();
            verdict["schema"] = json!(schema);
            assert_eq!(
                parse_verdict(&verdict.to_string()),
                Err(VerdictError::UnknownSchema(schema.into())),
                "{schema}"
            );
        }
        assert!(matches!(
            parse_verdict("{not json"),
            Err(VerdictError::Malformed(_))
        ));
        assert_eq!(
            unknown_schema_derived().verification,
            Verification::Unverified
        );
        assert_eq!(
            unknown_schema_derived().reasons[0].code(),
            Some(ReasonCode::UnknownSchemaVersion)
        );
    }

    #[test]
    fn each_of_the_seven_identity_fields_must_equal_the_stored_request() {
        let changes = [
            ("project", json!("other")),
            ("goal_id", json!("g-2")),
            ("task_id", json!("t-2")),
            ("request_id", json!("req-2")),
            ("event_id", json!("ev-2")),
            ("profile", json!("audit")),
            ("expected_revision", json!("bbbb")),
        ];
        for (field, value) in changes {
            let mut verdict = verdict_json();
            verdict[field] = value;
            let derived = derive(&verdict, &request_json());
            assert_eq!(derived.verification, Verification::Unverified, "{field}");
            assert!(
                codes(&derived).contains(&ReasonCode::IdentityMismatch),
                "{field}"
            );
        }
    }

    #[test]
    fn a_null_expected_revision_must_match_a_null_request() {
        let mut request = request_json();
        request["expected_revision"] = Value::Null;
        let derived = derive(&verdict_json(), &request);
        assert!(codes(&derived).contains(&ReasonCode::IdentityMismatch));
        let mut verdict = verdict_json();
        verdict["expected_revision"] = Value::Null;
        assert_eq!(
            derive(&verdict, &request).verification,
            Verification::Verified
        );
    }

    #[test]
    fn wd_compares_the_sha_itself_and_ignores_matches_expected() {
        let mut verdict = verdict_json();
        verdict["revision"]["sha"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        verdict["revision"]["matches_expected"] = json!(true);
        let derived = derive(&verdict, &request_json());
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::WrongRevision));

        let mut verdict = verdict_json();
        verdict["revision"]["matches_expected"] = json!(false);
        assert_eq!(
            derive(&verdict, &request_json()).verification,
            Verification::Verified
        );
    }

    #[test]
    fn a_request_with_no_expected_revision_skips_the_sha_check() {
        let mut request = request_json();
        request["expected_revision"] = Value::Null;
        let mut verdict = verdict_json();
        verdict["expected_revision"] = Value::Null;
        verdict["revision"]["sha"] = json!("cccc");
        assert_eq!(
            derive(&verdict, &request).verification,
            Verification::Verified
        );
    }

    #[test]
    fn a_required_ci_with_no_ci_criterion_cannot_be_verified() {
        let derived = derive(&verdict_json(), &with_ci_required(request_json()));
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::CiMissing));
    }

    #[test]
    fn without_a_stored_request_a_passing_verdict_is_unverified_and_never_adopts_identity() {
        let verdict = parse_verdict(&verdict_json().to_string()).unwrap();
        let derived = rederive_without_request(&verdict);
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::IdentityMismatch));
        assert!(codes(&derived).contains(&ReasonCode::ClaimMismatch));
        let mut rejected = verdict_json();
        rejected["verification"] = json!("rejected");
        let rejected = parse_verdict(&rejected.to_string()).unwrap();
        assert_eq!(
            rederive_without_request(&rejected).verification,
            Verification::Rejected
        );
    }

    #[test]
    fn ci_comes_from_the_stored_request_not_the_verdict() {
        let mut verdict = verdict_json();
        verdict["ci"] = json!({"required": false});
        let derived = derive(&verdict, &with_ci_required(request_json()));
        assert!(codes(&derived).contains(&ReasonCode::CiMissing));
        let derived = derive(&verdict_json(), &request_json());
        assert!(!codes(&derived).contains(&ReasonCode::CiMissing));
    }

    #[test]
    fn a_passing_ci_criterion_satisfies_a_required_ci() {
        let mut verdict = verdict_json();
        verdict["criteria"]
            .as_array_mut()
            .unwrap()
            .push(ci_criterion("pass", None));
        let derived = derive(&verdict, &with_ci_required(request_json()));
        assert_eq!(
            derived.verification,
            Verification::Verified,
            "{:?}",
            derived.reasons
        );
    }

    #[test]
    fn a_passing_ci_criterion_without_a_wellformed_ref_is_unverified_with_ci_missing() {
        for reference in [json!(null), json!(""), json!("ci:")] {
            let mut verdict = verdict_json();
            let mut entry = ci_criterion("pass", None);
            entry["evidence_ref"] = reference.clone();
            verdict["criteria"].as_array_mut().unwrap().push(entry);
            verdict["evidence_mode"] = json!("fixture");
            verdict["reasons"] = json!([{"code": "fixture_evidence"}]);
            verdict["acceptance"]["state"] = json!("accepted");
            verdict["acceptance"]["by"] = json!("human");
            let derived = derive(&verdict, &with_ci_required(request_json()));
            assert_eq!(
                derived.verification,
                Verification::Unverified,
                "{reference}"
            );
            assert!(
                codes(&derived).contains(&ReasonCode::CiMissing),
                "{reference}: {:?}",
                derived.reasons
            );
        }
    }

    #[test]
    fn a_failed_or_timed_out_ci_is_rejected() {
        for reason in [Some("failure"), Some("timed_out"), None] {
            let mut verdict = verdict_json();
            verdict["criteria"]
                .as_array_mut()
                .unwrap()
                .push(ci_criterion("fail", reason));
            let derived = derive(&verdict, &with_ci_required(request_json()));
            assert_eq!(derived.verification, Verification::Rejected, "{reason:?}");
            assert!(codes(&derived).contains(&ReasonCode::CiFailed));
        }
    }

    #[test]
    fn a_cancelled_ci_is_unverified_with_ci_cancelled() {
        let mut verdict = verdict_json();
        verdict["criteria"]
            .as_array_mut()
            .unwrap()
            .push(ci_criterion("fail", Some("run cancelled")));
        let derived = derive(&verdict, &with_ci_required(request_json()));
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::CiCancelled));
    }

    #[test]
    fn a_missing_or_stale_ci_outcome_is_ci_missing() {
        for outcome in ["missing", "stale", "not_applicable"] {
            let mut verdict = verdict_json();
            verdict["criteria"]
                .as_array_mut()
                .unwrap()
                .push(ci_criterion(outcome, None));
            let derived = derive(&verdict, &with_ci_required(request_json()));
            assert!(
                codes(&derived).contains(&ReasonCode::CiMissing),
                "{outcome}"
            );
            assert_eq!(derived.verification, Verification::Unverified);
        }
    }

    #[test]
    fn a_required_criterion_absent_from_the_verdict_is_evidence_missing() {
        let mut verdict = verdict_json();
        verdict["criteria"] = json!([]);
        let derived = derive(&verdict, &request_json());
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::EvidenceMissing));
    }

    #[test]
    fn an_optional_request_criterion_may_be_absent() {
        let derived = derive(&verdict_json(), &request_json());
        assert_eq!(derived.verification, Verification::Verified);
    }

    #[test]
    fn a_required_criterion_must_pass() {
        for outcome in ["fail", "missing", "not_applicable", "bogus"] {
            let mut verdict = verdict_json();
            verdict["criteria"][0]["outcome"] = json!(outcome);
            let derived = derive(&verdict, &request_json());
            assert_eq!(derived.verification, Verification::Unverified, "{outcome}");
            assert!(
                codes(&derived).contains(&ReasonCode::EvidenceMissing),
                "{outcome}"
            );
        }
        let mut verdict = verdict_json();
        verdict["criteria"][0]["outcome"] = json!("stale");
        assert!(codes(&derive(&verdict, &request_json())).contains(&ReasonCode::StaleResult));
    }

    #[test]
    fn a_self_reported_executor_is_named_self_reported() {
        let mut verdict = verdict_json();
        verdict["criteria"][0]["executor"] = json!("self-reported");
        let derived = derive(&verdict, &request_json());
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::SelfReported));
    }

    #[test]
    fn human_and_unknown_executors_are_untrusted() {
        for executor in ["human", "mystery"] {
            let mut verdict = verdict_json();
            verdict["criteria"][0]["executor"] = json!(executor);
            let derived = derive(&verdict, &request_json());
            assert_eq!(derived.verification, Verification::Unverified, "{executor}");
            assert!(
                codes(&derived).contains(&ReasonCode::UntrustedExecutor),
                "{executor}"
            );
        }
    }

    #[test]
    fn every_trusted_executor_is_accepted() {
        for executor in [
            "bee-test",
            "ci:github",
            "rerun:isolated-worktree",
            "reviewer",
        ] {
            let mut verdict = verdict_json();
            verdict["criteria"][0]["executor"] = json!(executor);
            assert_eq!(
                derive(&verdict, &request_json()).verification,
                Verification::Verified,
                "{executor}"
            );
        }
    }

    #[test]
    fn a_pass_without_wellformed_evidence_is_dangling() {
        for evidence in [json!(null), json!(""), json!("somewhere"), json!("ci:")] {
            let mut verdict = verdict_json();
            verdict["criteria"][0]["evidence_ref"] = evidence.clone();
            let derived = derive(&verdict, &request_json());
            assert!(
                codes(&derived).contains(&ReasonCode::DanglingEvidence),
                "{evidence}"
            );
            assert_eq!(derived.verification, Verification::Unverified);
        }
        for evidence in ["ci:99@aaaa", "artifact:docs/x.md@e3b0c442"] {
            let mut verdict = verdict_json();
            verdict["criteria"][0]["evidence_ref"] = json!(evidence);
            assert_eq!(
                derive(&verdict, &request_json()).verification,
                Verification::Verified,
                "{evidence}"
            );
        }
    }

    #[test]
    fn skipped_tests_never_count_as_pass() {
        let mut verdict = verdict_json();
        verdict["criteria"][0]["tests"] =
            json!({"ran": 3, "passed": 0, "failed": 0, "skipped": 3, "exit_code": 0});
        let derived = derive(&verdict, &request_json());
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::EvidenceMissing));
    }

    #[test]
    fn failed_tests_or_a_nonzero_exit_do_not_count_as_pass() {
        for tests in [
            json!({"ran": 3, "passed": 2, "failed": 1, "skipped": 0, "exit_code": 0}),
            json!({"ran": 3, "passed": 3, "failed": 0, "skipped": 0, "exit_code": 1}),
        ] {
            let mut verdict = verdict_json();
            verdict["criteria"][0]["tests"] = tests;
            assert_eq!(
                derive(&verdict, &request_json()).verification,
                Verification::Unverified
            );
        }
    }

    #[test]
    fn wd_never_upgrades_a_bee_unverified_or_rejected() {
        for claimed in ["unverified", "rejected"] {
            let mut verdict = verdict_json();
            verdict["verification"] = json!(claimed);
            let derived = derive(&verdict, &request_json());
            let want = if claimed == "rejected" {
                Verification::Rejected
            } else {
                Verification::Unverified
            };
            assert_eq!(derived.verification, want, "{claimed}");
            assert!(
                codes(&derived).contains(&ReasonCode::ClaimMismatch),
                "{claimed}"
            );
        }
    }

    #[test]
    fn wd_downgrades_a_bee_verified_that_fails_its_own_rules() {
        let mut verdict = verdict_json();
        verdict["criteria"][0]["executor"] = json!("self-reported");
        let derived = derive(&verdict, &request_json());
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::ClaimMismatch));
    }

    #[test]
    fn rejected_beats_unverified_beats_verified() {
        use Verification::*;
        assert_eq!(Verified.stricter(Unverified), Unverified);
        assert_eq!(Unverified.stricter(Verified), Unverified);
        assert_eq!(Unverified.stricter(Rejected), Rejected);
        assert_eq!(Rejected.stricter(Verified), Rejected);
        assert_eq!(Verified.stricter(Unknown), Unverified);
    }

    #[test]
    fn agreement_adds_no_claim_mismatch() {
        let mut verdict = verdict_json();
        verdict["criteria"][0]["outcome"] = json!("missing");
        verdict["verification"] = json!("unverified");
        let derived = derive(&verdict, &request_json());
        assert!(!codes(&derived).contains(&ReasonCode::ClaimMismatch));
    }

    #[test]
    fn bee_reasons_are_carried_through_unchanged() {
        let mut verdict = verdict_json();
        verdict["verification"] = json!("unverified");
        verdict["reasons"] = json!([{"code": "open_p1_review", "detail": "r1"}, "free text"]);
        let derived = derive(&verdict, &request_json());
        assert!(derived.reasons.contains(&Reason::Bee(
            json!({"code": "open_p1_review", "detail": "r1"})
        )));
        assert!(derived.reasons.contains(&Reason::Bee(json!("free text"))));
        assert_eq!(derived.verification, Verification::Unverified);
    }

    #[test]
    fn a_stale_verdict_flag_cannot_verify() {
        let mut verdict = verdict_json();
        verdict["stale"] = json!(true);
        let derived = derive(&verdict, &request_json());
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::StaleResult));
    }

    #[test]
    fn a_lowered_required_flag_is_criteria_changed_since_lock() {
        let mut verdict = verdict_json();
        verdict["criteria"][0]["required"] = json!(false);
        let derived = derive(&verdict, &request_json());
        assert!(codes(&derived).contains(&ReasonCode::CriteriaChangedSinceLock));
        assert_eq!(derived.verification, Verification::Unverified);
    }

    #[test]
    fn reason_codes_serialize_to_the_shared_snake_case_names() {
        let reason = Reason::wd(ReasonCode::UnknownSchemaVersion, Some("x"));
        assert_eq!(
            serde_json::to_value(&reason).unwrap(),
            json!({"code": "unknown_schema_version", "subject": "x"})
        );
        let all = [
            (ReasonCode::DanglingEvidence, "dangling_evidence"),
            (ReasonCode::EvidenceMissing, "evidence_missing"),
            (ReasonCode::CiRequirementLowered, "ci_requirement_lowered"),
            (
                ReasonCode::CriteriaChangedSinceLock,
                "criteria_changed_since_lock",
            ),
            (ReasonCode::IdentityMismatch, "identity_mismatch"),
            (ReasonCode::SelfReported, "self_reported"),
            (ReasonCode::UntrustedExecutor, "untrusted_executor"),
            (ReasonCode::CiFailed, "ci_failed"),
            (ReasonCode::CiCancelled, "ci_cancelled"),
            (ReasonCode::CiMissing, "ci_missing"),
            (ReasonCode::OpenP1Review, "open_p1_review"),
            (ReasonCode::WrongRevision, "wrong_revision"),
            (ReasonCode::StaleResult, "stale_result"),
            (ReasonCode::ClaimMismatch, "claim_mismatch"),
        ];
        for (code, name) in all {
            assert_eq!(serde_json::to_value(code).unwrap(), json!(name));
        }
    }

    #[test]
    fn the_request_ci_checks_default_to_ci_and_windows() {
        let request = Request::from_json(r#"{"schema":"bee-verify-request/1"}"#).unwrap();
        assert!(!request.ci.required);
        assert_eq!(request.ci.checks, vec!["CI", "Windows"]);
        let request = Request::from_json(r#"{"ci":{"required":true}}"#).unwrap();
        assert_eq!(request.ci.checks, vec!["CI", "Windows"]);
    }

    fn accepted(verdict: &mut Value) {
        verdict["acceptance"] = json!({
            "state": "accepted", "by": "human", "at": "2026-12-18T01:00:00Z",
            "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA},
            "confirmation_ref": "mailbox:confirm-1"
        });
    }

    fn state(verdict: &Value) -> AcceptanceState {
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        let request = Request::from_json(&request_json().to_string()).unwrap();
        acceptance_state(
            &verdict,
            &request,
            &AcceptAll,
            &TrustedFor(Some(HumanDecision::Accepted)),
        )
    }

    struct TrustedFor(Option<HumanDecision>);

    impl HumanDecisions for TrustedFor {
        fn decision(&self, scope: &AcceptanceScope) -> Option<HumanDecision> {
            let exact = scope.goal_id == "g-1"
                && scope.task_id == "t-1"
                && scope.revision.as_deref() == Some(SHA);
            exact.then_some(self.0).flatten()
        }
    }

    #[test]
    fn acceptance_needs_state_confirmation_ref_and_exact_scope() {
        let mut verdict = verdict_json();
        accepted(&mut verdict);
        assert_eq!(state(&verdict), AcceptanceState::Accepted);

        let mut no_ref = verdict.clone();
        no_ref["acceptance"]["confirmation_ref"] = json!("");
        assert_eq!(state(&no_ref), AcceptanceState::Pending);
        no_ref["acceptance"]["confirmation_ref"] = Value::Null;
        assert_eq!(state(&no_ref), AcceptanceState::Pending);

        for (field, value) in [
            ("goal_id", json!("g-9")),
            ("task_id", json!("t-9")),
            ("revision", json!("bbbb")),
            ("revision", Value::Null),
        ] {
            let mut scoped = verdict.clone();
            scoped["acceptance"]["scope"][field] = value;
            assert_eq!(state(&scoped), AcceptanceState::Pending, "{field}");
        }
    }

    #[test]
    fn human_declined_is_declined_and_other_states_stay_pending() {
        let mut verdict = verdict_json();
        verdict["acceptance"]["state"] = json!("declined");
        verdict["acceptance"]["by"] = json!("human");
        assert_eq!(state(&verdict), AcceptanceState::Declined);
        verdict["acceptance"]["by"] = json!("bee");
        assert_eq!(state(&verdict), AcceptanceState::Pending);
        assert_eq!(state(&verdict_json()), AcceptanceState::Pending);
        let mut none = verdict_json();
        none["acceptance"]["state"] = json!("not_required");
        assert_eq!(state(&none), AcceptanceState::Pending);
        none.as_object_mut().unwrap().remove("acceptance");
        assert_eq!(state(&none), AcceptanceState::Pending);
    }

    fn digest(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .fold(String::new(), |mut acc, b| {
                let _ = write!(acc, "{b:02x}");
                acc
            })
    }

    fn write(root: &Path, relative: &str, body: &str) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn record(head: &str, green: bool, exit: i64) -> String {
        json!({"head": head, "green": green, "commands": [{"cmd": "t", "exit": exit}]}).to_string()
    }

    type CiLog = std::rc::Rc<std::cell::RefCell<Vec<(String, String)>>>;

    fn project(ci: Result<(), String>) -> (tempfile::TempDir, ProjectResolver, CiLog) {
        let dir = tempfile::tempdir().unwrap();
        let log: CiLog = Default::default();
        let seen = log.clone();
        let resolver = ProjectResolver::new(
            dir.path().to_path_buf(),
            Box::new(move |run, sha, _| {
                seen.borrow_mut().push((run.into(), sha.into()));
                ci.clone()
            }),
        );
        (dir, resolver, log)
    }

    fn derive_with(resolver: &ProjectResolver, evidence: &str) -> Derived {
        let mut verdict = verdict_json();
        verdict["criteria"][0]["evidence_ref"] = json!(evidence);
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        let request = Request::from_json(&request_json().to_string()).unwrap();
        rederive(&verdict, &request, resolver)
    }

    #[test]
    fn a_dangling_record_path_is_unverified_with_dangling_evidence_and_claim_mismatch() {
        let (_dir, resolver, _) = project(Ok(()));
        let derived = derive_with(
            &resolver,
            &format!("bee-test-record:.bee/does-not-exist.json#{SHA}"),
        );
        assert_eq!(derived.verification, Verification::Unverified);
        let found = codes(&derived);
        assert!(found.contains(&ReasonCode::DanglingEvidence), "{found:?}");
        assert!(found.contains(&ReasonCode::ClaimMismatch), "{found:?}");
        assert!(derived
            .reasons
            .iter()
            .any(|r| matches!(r, Reason::Wd(w) if w.subject.as_deref().is_some_and(|s| s.starts_with("C1")))));
    }

    #[test]
    fn a_real_record_with_the_right_head_green_and_exit_zero_is_verified() {
        let (dir, resolver, _) = project(Ok(()));
        write(dir.path(), ".bee/tests/c1.json", &record(SHA, true, 0));
        let derived = derive_with(
            &resolver,
            &format!("bee-test-record:.bee/tests/c1.json#{SHA}"),
        );
        assert_eq!(derived.verification, Verification::Verified);
        assert!(derived.reasons.is_empty(), "{:?}", derived.reasons);
    }

    #[test]
    fn a_record_that_is_not_green_at_this_revision_is_unverified() {
        let other = "b".repeat(40);
        let cases = [
            ("head", record(&other, true, 0), SHA.to_string()),
            ("exit", record(SHA, true, 1), SHA.to_string()),
            ("green", record(SHA, false, 0), SHA.to_string()),
            (
                "no commands",
                json!({"head": SHA, "green": true, "commands": []}).to_string(),
                SHA.to_string(),
            ),
            ("ref sha", record(&other, true, 0), other.clone()),
            ("not json", "nope".to_string(), SHA.to_string()),
        ];
        for (name, body, sha) in cases {
            let (dir, resolver, _) = project(Ok(()));
            write(dir.path(), "rec.json", &body);
            let derived = derive_with(&resolver, &format!("bee-test-record:rec.json#{sha}"));
            assert_eq!(derived.verification, Verification::Unverified, "{name}");
            assert!(
                codes(&derived).contains(&ReasonCode::DanglingEvidence),
                "{name}"
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn parent_absolute_and_symlink_escapes_are_unverified() {
        let (dir, resolver, _) = project(Ok(()));
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "rec.json", &record(SHA, true, 0));
        let absolute = outside.path().join("rec.json");
        std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
        for path in [
            "../rec.json".to_string(),
            "a/../../rec.json".to_string(),
            absolute.display().to_string(),
            "link/rec.json".to_string(),
        ] {
            let derived = derive_with(&resolver, &format!("bee-test-record:{path}#{SHA}"));
            assert_eq!(derived.verification, Verification::Unverified, "{path}");
        }
    }

    #[test]
    fn an_artifact_must_match_its_digest() {
        let (dir, resolver, _) = project(Ok(()));
        write(dir.path(), "docs/x.md", "hello");
        let wrong = derive_with(
            &resolver,
            &format!("artifact:docs/x.md@{}", digest(b"other")),
        );
        assert_eq!(wrong.verification, Verification::Unverified);
        assert!(codes(&wrong).contains(&ReasonCode::DanglingEvidence));
        let right = derive_with(
            &resolver,
            &format!("artifact:docs/x.md@{}", digest(b"hello")),
        );
        assert_eq!(right.verification, Verification::Verified);
        assert!(right.reasons.is_empty(), "{:?}", right.reasons);
    }

    #[test]
    fn a_ci_ref_for_another_sha_or_run_id_never_reaches_the_ci_check() {
        let (_dir, resolver, log) = project(Ok(()));
        let other = "b".repeat(40);
        for reference in [
            format!("ci:123@{other}"),
            format!("ci:12a@{SHA}"),
            format!("ci:@{SHA}"),
            "ci:123".to_string(),
        ] {
            let derived = derive_with(&resolver, &reference);
            assert_eq!(
                derived.verification,
                Verification::Unverified,
                "{reference}"
            );
        }
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn the_ci_check_decides_a_matching_ci_ref() {
        let (_dir, resolver, log) = project(Err("conclusion failure".into()));
        let derived = derive_with(&resolver, &format!("ci:123@{SHA}"));
        assert_eq!(derived.verification, Verification::Unverified);
        assert!(codes(&derived).contains(&ReasonCode::DanglingEvidence));
        assert_eq!(
            log.borrow().as_slice(),
            [("123".to_string(), SHA.to_string())]
        );

        let (_dir, resolver, _) = project(Ok(()));
        let derived = derive_with(&resolver, &format!("ci:123@{SHA}"));
        assert_eq!(derived.verification, Verification::Verified);
        assert!(derived.reasons.is_empty(), "{:?}", derived.reasons);
    }

    #[test]
    fn an_unknown_evidence_kind_does_not_resolve() {
        let (_dir, resolver, _) = project(Ok(()));
        assert!(resolver.evidence("mailbox:x", Some(SHA)).is_err());
        assert!(RefuseAll
            .evidence(&format!("ci:1@{SHA}"), Some(SHA))
            .is_err());
    }

    #[test]
    fn a_passing_ci_criterion_with_a_dangling_ref_is_unverified() {
        let (_dir, resolver, _) = project(Err("no such run".into()));
        let mut verdict = verdict_json();
        verdict["criteria"]
            .as_array_mut()
            .unwrap()
            .push(ci_criterion("pass", None));
        verdict["criteria"][1]["evidence_ref"] = json!(format!("ci:123@{SHA}"));
        verdict["criteria"][0]["evidence_ref"] = json!("ci:1@aaaa");
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        let request = Request::from_json(&with_ci_required(request_json()).to_string()).unwrap();
        let derived = rederive(&verdict, &request, &resolver);
        assert_eq!(derived.verification, Verification::Unverified);
    }

    fn confirmation_state(
        resolver: &ProjectResolver,
        by: &str,
        confirmation_ref: &str,
        trusted: &dyn HumanDecisions,
    ) -> AcceptanceState {
        let mut verdict = verdict_json();
        accepted(&mut verdict);
        verdict["acceptance"]["by"] = json!(by);
        verdict["acceptance"]["confirmation_ref"] = json!(confirmation_ref);
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        let request = Request::from_json(&request_json().to_string()).unwrap();
        acceptance_state(&verdict, &request, resolver, trusted)
    }

    fn confirmation_body(task: &str) -> String {
        json!({"state": "accepted", "by": "human", "goal_id": "g-1", "task_id": task, "revision": SHA})
            .to_string()
    }

    #[test]
    fn accepted_needs_a_human_and_a_confirmation_that_resolves_for_this_scope() {
        let (dir, resolver, _) = project(Ok(()));
        let trusted = TrustedFor(Some(HumanDecision::Accepted));
        let good = confirmation_body("t-1");
        write(dir.path(), "c/ok.json", &good);
        let reference = format!("confirmation:c/ok.json@{}", digest(good.as_bytes()));
        assert_eq!(
            confirmation_state(&resolver, "human", &reference, &trusted),
            AcceptanceState::Accepted
        );
        assert_eq!(
            confirmation_state(&resolver, "agent", &reference, &trusted),
            AcceptanceState::Pending
        );
        assert_eq!(
            confirmation_state(&resolver, "human", "made-up", &trusted),
            AcceptanceState::Pending
        );

        let wrong = confirmation_body("t-9");
        write(dir.path(), "c/wrong.json", &wrong);
        let reference = format!("confirmation:c/wrong.json@{}", digest(wrong.as_bytes()));
        assert_eq!(
            confirmation_state(&resolver, "human", &reference, &trusted),
            AcceptanceState::Pending
        );

        let reference = format!("confirmation:c/ok.json@{}", digest(b"tampered"));
        assert_eq!(
            confirmation_state(&resolver, "human", &reference, &trusted),
            AcceptanceState::Pending
        );

        let by_agent = json!({"state": "accepted", "by": "agent", "goal_id": "g-1", "task_id": "t-1", "revision": SHA}).to_string();
        write(dir.path(), "c/agent.json", &by_agent);
        let reference = format!("confirmation:c/agent.json@{}", digest(by_agent.as_bytes()));
        assert_eq!(
            confirmation_state(&resolver, "human", &reference, &trusted),
            AcceptanceState::Pending
        );
    }

    #[test]
    fn a_self_written_confirmation_without_a_trusted_source_stays_pending() {
        let (dir, resolver, _) = project(Ok(()));
        let good = confirmation_body("t-1");
        write(dir.path(), "c/ok.json", &good);
        let reference = format!("confirmation:c/ok.json@{}", digest(good.as_bytes()));
        assert_eq!(
            confirmation_state(&resolver, "human", &reference, &NoTrustedSource),
            AcceptanceState::Pending
        );
        assert_eq!(
            confirmation_state(&resolver, "human", &reference, &TrustedFor(None)),
            AcceptanceState::Pending
        );
    }

    #[test]
    fn a_trusted_declined_decision_reads_declined_even_when_the_verdict_says_accepted() {
        let (dir, resolver, _) = project(Ok(()));
        let good = confirmation_body("t-1");
        write(dir.path(), "c/ok.json", &good);
        let reference = format!("confirmation:c/ok.json@{}", digest(good.as_bytes()));
        assert_eq!(
            confirmation_state(
                &resolver,
                "human",
                &reference,
                &TrustedFor(Some(HumanDecision::Declined))
            ),
            AcceptanceState::Declined
        );
    }

    #[test]
    fn a_request_with_no_required_criterion_and_no_required_ci_is_never_verified() {
        let resolver = AcceptAll;
        let request_for = |criteria: Value| {
            let mut request = request_json();
            request["criteria"] = criteria;
            Request::from_json(&request.to_string()).unwrap()
        };
        let mut claimed = verdict_json();
        claimed["verification"] = json!("verified");
        let verdict = parse_verdict(&claimed.to_string()).unwrap();
        let optional = |id: &str| json!({"criterion_id": id, "text": "x", "required": false, "scope": [], "evidence_kind": "test"});
        for criteria in [
            json!([optional("C2")]),
            json!([optional("C1"), optional("C2")]),
            json!([]),
        ] {
            let derived = rederive(&verdict, &request_for(criteria), &resolver);
            assert_eq!(derived.verification, Verification::Unverified);
            assert!(derived
                .reasons
                .iter()
                .any(|r| r.code() == Some(ReasonCode::EvidenceMissing)));
        }
    }
}
