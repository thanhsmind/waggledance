# bee.result/v1 fixtures

These nine files are WD-authored placeholders. They follow `docs/history/wd-goal-verification/protocol-v1.md` section 2 and are not output of a real Beehive CLI.

They stay until Beehive's real `bee result show --json` outputs replace them; the replacement carries the Beehive source SHA.

| File | Expected verdict |
|------|------------------|
| F01-code-pass | verified |
| F02-audit-pass-no-ci | verified |
| F03-wrong-sha | unverified |
| F04-self-reported-proof | unverified |
| F05-ci-failed | rejected |
| F06-missing-criterion | unverified |
| F07-unknown-version | unverified |
| F08-duplicate-event | same content digest as F01 |
| F09-late-result | verified |
