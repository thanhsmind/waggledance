# Source of this bundle

- Producer: Bee, `bee 2.135.0` (`bin/version.txt` of the bundle).
- Beehive SHA: `08075e20c`.
- Bundle: `/tmp/bee-wd-exchange/08075e20c/`, handed over by the Bee leader.
- `MANIFEST.sha256` sha256: `b58df20a8336e4664e5aa2f8f4c7a4bc8656722cfb7c12e09016296f570cf5f6`; `sha256sum -c MANIFEST.sha256` exited 0 on 2026-12-18.
- `bin/bee` sha256: `09451727fae72a9b6f506ec2ae70428f26316b0ff7b1cccc109e582dfb55d2ac`. The binary is not copied here.

`fixtures/` holds Bee's requests, expectations and the project store (`fixtures/store/`, with `dot-bee` standing for `.bee`). `outputs/` holds Bee's stdout (`<ID>.json`) and exit code (`<ID>.exit`) for every sample, and `outputs/RUN.md` gives the exact commands. Files are copied byte for byte; do not edit them.
