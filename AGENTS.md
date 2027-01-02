# AGENTS.md

This is a **public** repository. Keep personal details, private infrastructure, local paths and work context out of code, docs, commits, issues and pull requests.

`docs/design.md` says how everything works and why. Read the section you are about to change, and update it in the same commit. `web/AGENTS.md` covers the web app.

## Checks

Rust, which needs neither Node.js nor `web/dist`:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

One crate or one test file: `cargo test -p prince-inventory-core`, `cargo test -p prince-inventory-server --test health`.

Web app:

```bash
pnpm --dir web install --frozen-lockfile
pnpm --dir web typecheck
pnpm --dir web test
pnpm --dir web build
pnpm --dir web exec astryx doctor --built dist
```

The server with the web app inside, after `pnpm --dir web build`:

```bash
cargo clippy --workspace --all-targets --features prince-inventory-server/embed-web -- -D warnings
cargo test --workspace --features prince-inventory-server/embed-web
```

The preview script, after `pnpm --dir web build`:

```bash
cargo build --workspace --features prince-inventory-server/embed-web,rust-embed/debug-embed --bin prince-inventory --example sample_archive
bash scripts/preview.test.sh
```

## Before a pull request

After building a change, run `scripts/preview.sh`, try the change in a browser, and hand over the address with the script still running. Open the pull request only after the maintainer's OK.

## When you change

- **The API or the version:** `cargo run -p prince-inventory-server -- openapi > web/openapi.json`. A test fails until you do. The client in `web/src/api/generated/` is made from it and not committed.
- **`pinv`:** `crates/cli/SKILL.md` too, which `pinv skill` prints for agents.
- **The database:** a new file in `crates/server/migrations/`. Released ones never change, since the server refuses a database whose migrations differ.
- **The theme:** `pnpm --dir web exec astryx theme build src/themes/prince-inventory/princeInventoryTheme.ts`, and commit what it writes. The same after an Astryx upgrade.
- **A picture in the library:** read `pictures/AGENTS.md` first, which sets the drawing style.
- **What users notice:** a line under `## Unreleased` at the top of `CHANGELOG.md`; add the heading if it is missing.

## Rules

- `crates/core` has no database or HTTP dependency.
- The server's `embed-web` feature stays optional, so that `cargo test --workspace` works without a built web app.
- `pinv` never takes a token as an option, which process lists would show.
- Every route is registered under an access level in `crates/server/src/api/mod.rs`. One outside them is open to anyone.
- All `@astryxdesign/*` packages have the same exact version, without `^`.
- `web/src/astryx-themes.ts` is changed only by `astryx theme add|use|remove`.
- `.github/workflows/release.yml` is written by `dist generate`. Change `dist-workspace.toml` or `.github/build-setup.yml` instead.
- No job runs on a GitHub-hosted Mac: macOS builds use the self-hosted `prince-inventory-macos` runner.
- No Tailwind, and no `@stylexjs/unplugin` unless the app gets StyleX overrides of its own.

## Merging

`main` takes changes through pull requests only, with its checks green and every review thread resolved. `.github/rulesets/main.json` is a copy of that ruleset, which GitHub does not read: after changing the file, apply it in the repository's ruleset settings, and the other way round. A renamed CI job has to be renamed in both, or no pull request can merge.

## Release

1. Set the version in `Cargo.toml` and `web/package.json`. Update `web/openapi.json`, which also updates `Cargo.lock`; commit both. Write `THIRD-PARTY-LICENSES.txt` again with the command in `docs/design.md`, "Third-party licenses". Rename `## Unreleased` in `CHANGELOG.md` to `## vX.Y.Z`: that section becomes the text of the release.
2. Merge, then push the tag `vX.Y.Z` on the merge commit. It publishes the container image and `pinv`, with one version for both, and deploys the live demo.

A pushed tag cannot be moved or deleted. If a release fails and needs a fix, it gets the next version. If only `publish-homebrew-formula` fails because of `HOMEBREW_TAP_TOKEN`, renew the secret and rerun the failed jobs.
