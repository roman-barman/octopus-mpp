# Tasks

The group is one pull request, `chore/ballista-56-upgrade`. `Cargo.lock` does not count toward the size limit.

## 1. Engine set 56

- [ ] 1.1 In the root `Cargo.toml`, pin the four Ballista crates to `=56.0.0`, `datafusion` and `datafusion-proto` to `=56.0.0`, `arrow` and `arrow-flight` to `=60.2.0`, and `object_store` to `=0.14.2`; remove `deltalake` there and in `crates/octopus-catalog/Cargo.toml`; drop the `tracing` feature of `ballista-scheduler`; rewrite the comments that explain the old set (design D1, D2); update `Cargo.lock`. Verify `cargo check --workspace --all-targets` passes, and `cargo tree -i` for `datafusion`, `arrow`, and `object_store` reports one version each
- [ ] 1.2 Set `CARGO_DENY_VERSION` in `.github/workflows/ci.yml` and the README install command to 0.22.3 (design D6). Verify `cargo deny --version` prints 0.22.3 locally, `grep -rn '0\.20\.2' README.md .github` finds nothing, and the `deny` job passes on the pull request
- [ ] 1.3 Update `deny.toml` per design D3: remove the two `quick-xml` ignores and the ten unmatched `skip` entries, add the three `parking_lot` entries, correct outdated reasons. Verify `cargo deny check` passes and prints no `unmatched-skip`, `unnecessary-skip`, or `advisory-not-detected` warning
- [ ] 1.4 Write `docs/adr/0008-engine-set-56.md` (design D4) and add it to the ADR table in `docs/architecture.md`; change Ballista 55 to 56 in `docs/architecture.md`; in the README "Building blocks" table, set DataFusion and Ballista to 56 and say that delta-rs is added with Delta Lake support, on its first release for DataFusion 56. Verify `grep -nE '55|deltalake' README.md docs/architecture.md` finds no outdated version statement
- [ ] 1.5 Update `v1-read-only-engine` (design D5): the versions in its `proposal.md` and in the Context, D2, D7, and D12 of its `design.md`, naming release 56.0.0 instead of `main` on 2026-11-06 or 2026-11-11; the Context, D8, and Open Questions say that delta-rs 1.1 was examined, that group 9 needs a release for DataFusion 56, and that custom scan leaves need a partition resolver (Context of this design); the stop before group 9 and task 9.1 in its `tasks.md` gain that precondition, with a git pin as the owner's alternative. Verify `openspec validate v1-read-only-engine --strict` passes, and every hit of `grep -nE '\b(55|59)\b|2026-11-(06|11)'` over its three files is completed task 1.3, the date of an owner decision, or a statement about delta-rs 1.1
- [ ] 1.6 Run all six gates with the commands of the README "Quality gates" table, and `scripts/ci/pr-size.sh origin/main`. Verify every command passes, and report the results in the pull request body

## Workflow follow-up

- Archive this change after the implementation pull request is merged.
