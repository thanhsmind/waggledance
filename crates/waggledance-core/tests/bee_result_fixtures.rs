use waggledance_core::bee_result::{
    content_digest, evaluate_raw, parse_value, BeeResultError, Claim, Expectation, Reason, Verdict,
};

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/bee-result-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
}

fn expectation(request_id: &str, revision: Option<&str>, criteria: &[&str]) -> Expectation {
    Expectation {
        project: "waggledance".into(),
        request_id: request_id.into(),
        expected_revision: revision.map(String::from),
        required_criteria: criteria.iter().map(|c| c.to_string()).collect(),
    }
}

fn verdict(name: &str, exp: &Expectation) -> Verdict {
    evaluate_raw(&fixture(name), exp).expect("fixture parses")
}

#[test]
fn bee_result_f01_and_f02_verify() {
    let f01 = verdict(
        "F01-code-pass",
        &expectation("req-1", Some(SHA_A), &["C1", "C2"]),
    );
    let f02 = verdict("F02-audit-pass-no-ci", &expectation("req-2", None, &["C1"]));
    assert_eq!(f01, Verdict::Verified(vec![]));
    assert_eq!(f02, Verdict::Verified(vec![]));
}

#[test]
fn bee_result_f05_ci_failure_rejects() {
    let got = verdict(
        "F05-ci-failed",
        &expectation("req-5", Some(SHA_A), &["C1", "C2"]),
    );
    assert_eq!(
        got,
        Verdict::Rejected(vec![
            Reason::CiFailed,
            Reason::ClaimMismatch {
                claimed: waggledance_core::bee_result::Claim::Verified,
                derived: waggledance_core::bee_result::Claim::Rejected,
            }
        ])
    );
}

#[test]
fn bee_result_unverified_fixtures_name_their_reason() {
    let sha = Some(SHA_A);
    let cases = [
        (
            "F03-wrong-sha",
            expectation("req-3", sha, &["C1", "C2"]),
            "ShaMismatch",
        ),
        (
            "F04-self-reported-proof",
            expectation("req-4", sha, &["C1", "C2"]),
            "SelfReported",
        ),
        (
            "F06-missing-criterion",
            expectation("req-6", sha, &["C1", "C2"]),
            "MissingCriterion",
        ),
        (
            "F07-unknown-version",
            expectation("req-7", sha, &["C1", "C2"]),
            "UnknownSchema",
        ),
    ];
    for (name, exp, reason) in cases {
        match verdict(name, &exp) {
            Verdict::Unverified(reasons) => {
                let rendered = format!("{reasons:?}");
                assert!(rendered.contains(reason), "{name}: {rendered}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
}

#[test]
fn bee_result_f08_shares_the_f01_digest() {
    let f01 = fixture("F01-code-pass");
    let f08 = fixture("F08-duplicate-event");
    assert_ne!(f01, f08);
    assert_eq!(content_digest(&f01), content_digest(&f08));
    assert_ne!(
        content_digest(&f01),
        content_digest(&fixture("F09-late-result"))
    );
}

#[test]
fn bee_result_f09_late_result_still_derives_verified() {
    let got = verdict(
        "F09-late-result",
        &expectation("req-9", Some(SHA_A), &["C1", "C2"]),
    );
    assert_eq!(got, Verdict::Verified(vec![]));
}

#[test]
fn bee_result_parse_value_refuses_other_majors_and_garbage() {
    assert_eq!(
        parse_value(&fixture("F07-unknown-version")),
        Err(BeeResultError::UnknownSchema("bee.result/2.0".into()))
    );
    assert!(parse_value(&fixture("F01-code-pass")).is_ok());
    assert!(matches!(
        parse_value("not json"),
        Err(BeeResultError::Malformed(_))
    ));
}

fn base() -> serde_json::Value {
    serde_json::json!({
        "schema": "bee.result/v1",
        "project": "waggledance",
        "request_id": "req-x",
        "revision": {"kind": "git", "sha": SHA_A, "branch": "main"},
        "verification": "verified",
        "criteria": [
            {"criterion_id": "C1", "outcome": "pass", "evidence_ref": {"kind": "test_run", "source": "runner"}}
        ],
        "ci": {"required": true, "conclusion": "success"}
    })
}

fn judge(value: &serde_json::Value, criteria: &[&str]) -> Verdict {
    evaluate_raw(
        &value.to_string(),
        &expectation("req-x", Some(SHA_A), criteria),
    )
    .expect("inline result parses")
}

#[test]
fn bee_result_base_document_verifies() {
    assert_eq!(judge(&base(), &["C1"]), Verdict::Verified(vec![]));
}

#[test]
fn bee_result_optional_criterion_failing_does_not_reject() {
    let mut value = base();
    value["criteria"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!(
            {"criterion_id": "C9", "outcome": "fail", "evidence_ref": {"source": "runner"}}
        ));
    assert_eq!(judge(&value, &["C1"]), Verdict::Verified(vec![]));
}

#[test]
fn bee_result_required_ci_missing_is_unverified() {
    let mut value = base();
    value["verification"] = "unverified".into();
    value["ci"]["conclusion"] = "missing".into();
    assert_eq!(
        judge(&value, &["C1"]),
        Verdict::Unverified(vec![Reason::CiNotSuccess])
    );
    value["ci"].as_object_mut().unwrap().remove("conclusion");
    assert_eq!(
        judge(&value, &["C1"]),
        Verdict::Unverified(vec![Reason::CiNotSuccess])
    );
}

#[test]
fn bee_result_ci_not_required_ignores_ci_block() {
    for conclusion in ["failure", "cancelled", "missing"] {
        let mut value = base();
        value["ci"] = serde_json::json!({"required": false, "conclusion": conclusion});
        assert_eq!(
            judge(&value, &["C1"]),
            Verdict::Verified(vec![]),
            "{conclusion}"
        );
    }
}

#[test]
fn bee_result_claimed_verified_but_derived_unverified_records_claim_mismatch() {
    let mut value = base();
    value["criteria"][0]["evidence_ref"]["source"] = "self_reported".into();
    assert_eq!(
        judge(&value, &["C1"]),
        Verdict::Unverified(vec![
            Reason::SelfReported("C1".into()),
            Reason::ClaimMismatch {
                claimed: Claim::Verified,
                derived: Claim::Unverified,
            },
        ])
    );
}

#[test]
fn bee_result_claimed_unverified_but_derived_verified_records_claim_mismatch() {
    let mut value = base();
    value["verification"] = "unverified".into();
    assert_eq!(
        judge(&value, &["C1"]),
        Verdict::Verified(vec![Reason::ClaimMismatch {
            claimed: Claim::Unverified,
            derived: Claim::Verified,
        }])
    );
}

#[test]
fn bee_result_claimed_rejected_but_derived_verified_records_claim_mismatch() {
    let mut value = base();
    value["verification"] = "rejected".into();
    assert_eq!(
        judge(&value, &["C1"]),
        Verdict::Verified(vec![Reason::ClaimMismatch {
            claimed: Claim::Rejected,
            derived: Claim::Verified,
        }])
    );
}

#[test]
fn bee_result_claimed_rejected_but_derived_unverified_records_claim_mismatch() {
    let mut value = base();
    value["verification"] = "rejected".into();
    value["ci"]["conclusion"] = "missing".into();
    assert_eq!(
        judge(&value, &["C1"]),
        Verdict::Unverified(vec![
            Reason::CiNotSuccess,
            Reason::ClaimMismatch {
                claimed: Claim::Rejected,
                derived: Claim::Unverified,
            },
        ])
    );
}

#[test]
fn bee_result_schema_two_is_unverified() {
    let mut value = base();
    value["schema"] = "bee.result/2.0".into();
    match judge(&value, &["C1"]) {
        Verdict::Unverified(reasons) => assert_eq!(reasons[0], Reason::UnknownSchema),
        other => panic!("{other:?}"),
    }
}

#[test]
fn bee_result_minor_version_with_unknown_fields_still_parses() {
    let mut value = base();
    value["schema"] = "bee.result/1.3".into();
    value["future_field"] = serde_json::json!({"nested": [1, 2, 3]});
    value["criteria"][0]["new_hint"] = "x".into();
    value["ci"]["attempts"] = 2.into();
    assert!(parse_value(&value.to_string()).is_ok());
    assert_eq!(judge(&value, &["C1"]), Verdict::Verified(vec![]));
}

#[test]
fn bee_result_empty_criteria_with_required_ids_is_unverified() {
    let mut value = base();
    value["verification"] = "unverified".into();
    value["criteria"] = serde_json::json!([]);
    assert_eq!(
        judge(&value, &["C1", "C2"]),
        Verdict::Unverified(vec![
            Reason::MissingCriterion("C1".into()),
            Reason::MissingCriterion("C2".into()),
        ])
    );
}

#[test]
fn bee_result_garbage_json_is_a_parse_error() {
    let exp = expectation("req-x", None, &["C1"]);
    for raw in ["", "{not json", "[]", "{\"project\":\"waggledance\"}"] {
        assert!(
            matches!(evaluate_raw(raw, &exp), Err(BeeResultError::Malformed(_))),
            "{raw:?}"
        );
    }
}

fn with_derived(derived: Claim) -> serde_json::Value {
    let mut value = base();
    match derived {
        Claim::Unverified => value["ci"]["conclusion"] = "missing".into(),
        Claim::Rejected => value["ci"]["conclusion"] = "failure".into(),
        _ => {}
    }
    value
}

fn claim_name(claim: Claim) -> &'static str {
    match claim {
        Claim::Verified => "verified",
        Claim::Unverified => "unverified",
        Claim::Rejected => "rejected",
        Claim::Other => "other",
    }
}

fn mismatches(verdict: &Verdict) -> Vec<Reason> {
    verdict
        .reasons()
        .iter()
        .filter(|reason| matches!(reason, Reason::ClaimMismatch { .. }))
        .cloned()
        .collect()
}

const CLAIMS: [Claim; 3] = [Claim::Verified, Claim::Unverified, Claim::Rejected];

#[test]
fn bee_result_every_claim_and_verdict_pair_records_mismatch_only_when_unequal() {
    let mut unequal = 0;
    for derived in CLAIMS {
        for claimed in CLAIMS {
            let mut value = with_derived(derived);
            value["verification"] = claim_name(claimed).into();
            let verdict = judge(&value, &["C1"]);
            let pair = format!("claimed {claimed:?}, derived {derived:?}");
            assert_eq!(verdict.claim(), derived, "{pair}");
            let expected = if claimed == derived {
                vec![]
            } else {
                unequal += 1;
                vec![Reason::ClaimMismatch { claimed, derived }]
            };
            assert_eq!(mismatches(&verdict), expected, "{pair}");
        }
    }
    assert_eq!(unequal, 6);
}

#[test]
fn bee_result_missing_claim_records_no_mismatch() {
    for derived in CLAIMS {
        let mut value = with_derived(derived);
        value.as_object_mut().unwrap().remove("verification");
        let verdict = judge(&value, &["C1"]);
        assert_eq!(verdict.claim(), derived, "{derived:?}");
        assert_eq!(mismatches(&verdict), vec![], "{derived:?}");
    }
}
