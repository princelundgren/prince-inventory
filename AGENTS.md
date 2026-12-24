# AGENTS.md

**`princelundgren/prince-inventory` is a public MIT repository.** Keep personal details, private infrastructure names, local paths, and employer/work context out of code, docs, commits, issues, and PR text.

## Verification Commands

Rust (works without Node.js or `web/dist`):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Web (`web/`):

```bash
pnpm --dir web install --frozen-lockfile
pnpm --dir web typecheck
pnpm --dir web test
pnpm --dir web build
pnpm --dir web exec astryx doctor --built dist
```

Embedded web check (run after `pnpm --dir web build`):

```bash
cargo clippy --workspace --all-targets --features prince-inventory-server/embed-web -- -D warnings
cargo test --workspace --features prince-inventory-server/embed-web
```

Single-crate or single-test checks: `cargo test -p prince-inventory-core`, `cargo test -p prince-inventory-server --test health`.

## Architecture and Invariants

- See `docs/design.md` for the alternatives comparison, data model, API/auth/CLI contract, and milestones.
- `crates/core` stays pure domain models and validation with zero DB or HTTP dependencies.
- `crates/server`'s `embed-web` feature stays optional so `cargo test --workspace` passes without building `web/`.
- `pinv` reads bearer tokens from `--token-file`, `PINV_TOKEN` or the config file's `token_file`; never add a raw `--token` argv flag.
- After an API change, run `cargo run -p prince-inventory-server -- openapi > web/openapi.json`; the client in `web/src/api/generated/` is generated from it and not committed.
- In `web/`, follow `web/AGENTS.md` for Astryx usage and CLI commands.
- Keep all `@astryxdesign/*` packages pinned to the exact same version (no `^`).
- Never hand-edit `web/src/astryx-themes.ts`; manage it with `astryx theme add|use|remove`.
- Do not add Tailwind or `@stylexjs/unplugin` unless custom StyleX overrides are explicitly introduced.
