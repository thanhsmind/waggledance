# RUN: bee verdict outputs for commit 08075e20c

Binary: `/tmp/bee-wd-exchange/08075e20c/bin/bee` (see bin/bee.sha256 and bin/version.txt). Fixtures: `/tmp/bee-wd-exchange/08075e20c/fixtures`.

Each fixture gets a fresh project dir `<P>` = `mktemp -d /tmp/vr19.ZVMbsd/proj.XXXXXX`, set up as:

```
cp -r /tmp/bee-wd-exchange/08075e20c/fixtures/store/. <P>/ && mv <P>/dot-bee <P>/.bee
printf '%s\n' '{"version":1,"completed":true}' > <P>/.bee/onboarding.json
printf '%s\n' '{"phase":"executing","gates":{}}' > <P>/.bee/state.json
printf '%s\n' '{}' > <P>/.bee/config.json
```

Every bee command runs with working dir `<P>` and env `BEEHIVE_CONFIG_DIR=<P>/global`. Stdout goes to the named output file. The exit code goes to the matching `.exit` file.

X1 and X2: `<P>/<name>.run.json` is the fixture request with every `__MARKER_DIR__` replaced by `<P>`. Nothing else changes.

## F01 (F01-code-pass)

Working dir: `/tmp/vr19.ZVMbsd/proj.LlyQ3S`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F01-code-pass.request.json --json > outputs/F01.json    # exit 0
```

## F02 (F02-audit-pass-no-ci)

Working dir: `/tmp/vr19.ZVMbsd/proj.v4Syn0`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F02-audit-pass-no-ci.request.json --json > outputs/F02.json    # exit 0
```

## F03 (F03-wrong-sha)

Working dir: `/tmp/vr19.ZVMbsd/proj.sU7K2B`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F03-wrong-sha.request.json --json > outputs/F03.json    # exit 0
```

## F04 (F04-self-reported-proof)

Working dir: `/tmp/vr19.ZVMbsd/proj.SuYf14`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F04-self-reported-proof.request.json --json > outputs/F04.json    # exit 0
```

## F05 (F05-ci-failed)

Working dir: `/tmp/vr19.ZVMbsd/proj.8vPMu3`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F05-ci-failed.request.json --json > outputs/F05.json    # exit 0
```

## F06 (F06-missing-criterion-evidence)

Working dir: `/tmp/vr19.ZVMbsd/proj.3LQBJy`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F06-missing-criterion-evidence.request.json --json > outputs/F06.json    # exit 0
```

## F07 (F07-unknown-schema-version)

Working dir: `/tmp/vr19.ZVMbsd/proj.yRk928`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F07-unknown-schema-version.request.json --json > outputs/F07.json    # exit 2
```

## F08 (F08-duplicate-event)

Working dir: `/tmp/vr19.ZVMbsd/proj.5bzgib`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F08-duplicate-event.pre.request.json --json > outputs/F08.pre.json    # exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F08-duplicate-event.request.json --json > outputs/F08.json    # exit 0
```

## F09 (F09-late-result)

Working dir: `/tmp/vr19.ZVMbsd/proj.hMvmQc`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F09-late-result.pre.request.json --json > outputs/F09.pre.json    # exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F09-late-result.request.json --json > outputs/F09.json    # exit 0
```

## F10 (F10-ci-requirement-lowered-after-lock)

Working dir: `/tmp/vr19.ZVMbsd/proj.3mQYSs`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict criteria lock --request /tmp/bee-wd-exchange/08075e20c/fixtures/F10-ci-requirement-lowered-after-lock.lock.request.json --json > outputs/F10.lock.json    # exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F10-ci-requirement-lowered-after-lock.request.json --json > outputs/F10.json    # exit 0
```

## F11 (F11-human-actor-declined)

Working dir: `/tmp/vr19.ZVMbsd/proj.eUDlkE`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F11-human-actor-declined.request.json --json > outputs/F11.json    # exit 0
```

## F12 (F12-task-swapped-against-lock)

Working dir: `/tmp/vr19.ZVMbsd/proj.X3n7F2`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict criteria lock --request /tmp/bee-wd-exchange/08075e20c/fixtures/F12-task-swapped-against-lock.lock.request.json --json > outputs/F12.lock.json    # exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F12-task-swapped-against-lock.request.json --json > outputs/F12.json    # exit 0
```

## F13 (F13-proof-record-does-not-exist)

Working dir: `/tmp/vr19.ZVMbsd/proj.4NDhsi`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F13-proof-record-does-not-exist.request.json --json > outputs/F13.json    # exit 0
```

## F14 (F14-ci-cancelled)

Working dir: `/tmp/vr19.ZVMbsd/proj.gtpkqx`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F14-ci-cancelled.request.json --json > outputs/F14.json    # exit 0
```

## F15 (F15-open-p1-review)

Working dir: `/tmp/vr19.ZVMbsd/proj.6WKwID`

```
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/bee-wd-exchange/08075e20c/fixtures/F15-open-p1-review.request.json --json > outputs/F15.json    # exit 0
```

## X1 (X1-shell-in-criteria-and-ref)

Working dir: `/tmp/vr19.ZVMbsd/proj.rLFYQu`

```
sed 's|__MARKER_DIR__|/tmp/vr19.ZVMbsd/proj.rLFYQu|g' /tmp/bee-wd-exchange/08075e20c/fixtures/X1-shell-in-criteria-and-ref.request.json > /tmp/vr19.ZVMbsd/proj.rLFYQu/X1-shell-in-criteria-and-ref.run.json
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict criteria lock --request /tmp/vr19.ZVMbsd/proj.rLFYQu/X1-shell-in-criteria-and-ref.run.json --json > outputs/X1.lock.json    # exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/vr19.ZVMbsd/proj.rLFYQu/X1-shell-in-criteria-and-ref.run.json --json > outputs/X1.json    # exit 0
```

## X2 (X2-claims-pass-self-reported)

Working dir: `/tmp/vr19.ZVMbsd/proj.nTmdAr`

```
sed 's|__MARKER_DIR__|/tmp/vr19.ZVMbsd/proj.nTmdAr|g' /tmp/bee-wd-exchange/08075e20c/fixtures/X2-claims-pass-self-reported.request.json > /tmp/vr19.ZVMbsd/proj.nTmdAr/X2-claims-pass-self-reported.run.json
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict criteria lock --request /tmp/vr19.ZVMbsd/proj.nTmdAr/X2-claims-pass-self-reported.run.json --json > outputs/X2.lock.json    # exit 0
/tmp/bee-wd-exchange/08075e20c/bin/bee verdict check --request /tmp/vr19.ZVMbsd/proj.nTmdAr/X2-claims-pass-self-reported.run.json --json > outputs/X2.json    # exit 0
```

Stderr of every command was one timing line `[bee] verdict check <n>ms` or `[bee] verdict criteria lock <n>ms`. It is not kept in the bundle.

The `sed` lines for X1 and X2 show the replacement. It actually ran as a literal string replace: `python3 -I -c 'import sys;p,o,m=sys.argv[1:];open(o,"w").write(open(p).read().replace("__MARKER_DIR__",m))' <fixture request> <P>/<name>.run.json <P>`.
