# Changelog

All notable changes to OBSELETE are documented in this file.

## [0.0.4] - 2026-12-02

### Added
- Original OBSELETE syntax (`::`, `=>`, `:=`, `:~`, `@Type`, `>>`, `out`) alongside legacy aliases.
- Crisp systems primitives (`guard`, `scrub`, `cycles`, `leaks`, `reclaim`, `bool`, `true`, `false`).
- `obs build <in.obs> -o <out.nox|out.non>` unified CLI command and `cork shade` subcommand.
- Opt-in `--deny-density` flag for AST information density enforcement (defaults to warning).
- Negative compile-time test suite (`stage0/tests/linear_negative_tests.rs`) proving all 5 affine linear invariants.
- End-to-end proof examples under `examples/` (`hello.obs`, `file_copy.obs`, `wasm_math.obs`).
- `docs/SPEC.md`, `CONTRIBUTING.md`, and `SHA256SUMS.txt` CI generation.

### Changed
- Fixed `vault/vector.obs` to implement bounds-checked packed fixed-capacity vector operations with deterministic output.
- Hardened `vault/crypto.obs` to clearly mark clock-mixed `nyx()` entropy as non-cryptographic toy entropy.
- Built `cork.exe`, `obs.exe`, and `obselete-syntax-0.0.1.vsix` from source in CI/release workflows instead of committing binaries.
