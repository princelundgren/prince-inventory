# Prince Inventory — Design

## Overview and Goals

Prince Inventory is a self-hosted, single-household inventory system built in Rust with SQLite storage, an optional embedded React SPA, and a standalone CLI (`pinv`). It keeps the database schema minimal and lets users define typed custom fields for tools, hardware, single-board computers, purchases, and consumables.

- **Single-binary deployment**: One Rust server binary (`prince-inventory`) serves the REST API, SQLite storage, and (when built with `--features embed-web`) the compiled React SPA.
- **Minimal core + typed custom fields**: Core tables store identity, quantity, location hierarchy, tags, and content-addressed attachments; domain-specific attributes live in Spoolman-style typed custom field definitions (`extra_field_definitions`).
- **Shared Rust core**: Domain models, validation, and the typed HTTP client live in library crates reused across the server, CLI, and future native clients.
- **CLI-first AI harness interface**: `pinv` provides deterministic `--json`, `--dry-run`, `--yes`, and exit-code contracts so both humans and CLI-based AI agents can inspect schemas and manage inventory safely.
- **Lossless portability**: Full-fidelity `.tar.gz` archives preserve items, nested locations, tags, custom-field schemas/values, and attachment bytes.

## Non-Goals (v0.1)

- Multi-tenant SaaS, user teams, or role-based access control beyond single-household admin + scoped API keys.
- Enterprise procurement, ERP, accounting, or depreciation ledgers.
- OIDC/reverse-proxy SSO, QR label generation, built-in MCP server, desktop GUI, and mobile companion apps (tracked on milestone `M5: Post-v1 Roadmap`).

## Comparison of Existing Alternatives

Before starting a new build, six self-hosted inventory systems were compared (repository metadata verified on GitHub on 2026-12-22):

| Project | Stack | License | Focus | Why it falls short here |
| --- | --- | --- | --- | --- |
| [Homebox](https://github.com/sysadminsmedia/homebox) | Go, Vue | AGPL-3.0 | Home asset & organization | Closest fit as a lightweight single binary, but bakes asset/warranty/purchase columns into the core schema, offers weaker typed custom-field schema governance, and lacks a first-class agent-oriented CLI contract. |
| [Snipe-IT](https://github.com/grokability/snipe-it) | PHP (Laravel/Blade) | AGPL-3.0 | IT asset & license management | Heavy PHP + MySQL/MariaDB runtime and IT-department workflows (checkouts, seat licensing, approvals) far exceed household/workshop inventory needs. |
| [InvenTree](https://github.com/inventree/InvenTree) | Python (Django), TypeScript | MIT | Manufacturing & parts BOMs | Multi-service deployment (Django, background worker, database) and manufacturing/order complexity are excessive for personal tracking. |
| [Shelf](https://github.com/Shelf-nu/shelf.nu) | TypeScript | AGPL-3.0 (companion app: PolyForm Internal Use) | Team equipment booking & QR | Requires a PostgreSQL/Supabase-style stack, centers on team custody/booking, and uses copyleft/non-permissive licensing rather than MIT. |
| [Part-DB](https://github.com/Part-DB/Part-DB-server) | PHP (Symfony/Twig) | AGPL-3.0 | Electronic components | Tailored to EDA footprints, suppliers, and component catalogs rather than mixed tools, hardware, and consumables; PHP/Symfony runtime footprint (SQLite by default, optional MySQL/PostgreSQL). |
| [Grocy](https://github.com/grocy/grocy) | PHP, JavaScript | MIT | Groceries & household ERP | Supports custom fields and file/image attachments, but centers on expiry dates, chores, recipes, and meal plans rather than nested storage locations and durable equipment; PHP runtime footprint. |

**Decision**: Build a focused MIT-licensed Rust + SQLite system combining Homebox's single-binary simplicity with Spoolman-style typed custom fields, a strict agent-friendly CLI contract, and lossless archive backups.

## Architecture

The repository is a Cargo workspace paired with an independent `web/` package:

```text
crates/core      Pure domain types, validation, zero DB/HTTP deps
   ├── crates/client   Typed async HTTP client (reqwest + rustls)
   │      └── crates/cli      Standalone `pinv` binary + bundled SKILL.md
   └── crates/server   Axum REST API + SQLite + optional `embed-web` (web/dist)

web/             React 19, TypeScript, Vite, pnpm, React Router, TanStack Query, Astryx
```

- **`crates/core`**: Pure Rust models and validation rules (e.g., field key syntax, bounds, name normalization) with no database or HTTP dependencies so every consumer shares identical invariants.
- **`crates/client`**: Async HTTP client targeting `/api/v1/*` with bearer token support, shared by `pinv` and future native desktop clients.
- **`crates/server`**: Axum HTTP server backed by SQLite (`sqlx`). Static asset embedding (`rust-embed` + `mime_guess`) is gated behind the optional Cargo feature `embed-web` so backend builds and `cargo test --workspace` succeed without Node.js, pnpm, or a built `web/dist/`.
- **`crates/cli`**: Standalone `pinv` CLI binary using `crates/client` and `crates/core`.
- **`web/`**: React 19 + TypeScript + Vite SPA styled exclusively with Astryx (`@astryxdesign/core`, `@astryxdesign/theme-neutral`, and `@astryxdesign/cli`, pinned lockstep). No Tailwind and no `@stylexjs/unplugin` unless custom StyleX overrides are added later.

## Data Model and Storage

SQLite runs with `WAL` journal mode, `foreign_keys = ON`, and a connection `busy_timeout`. Item, location, tag and attachment IDs are integers, never reused. Item and location descriptions are at most 16384 characters. Core tables:

- **`items`**: `id`, `name`, `description`, `quantity` (a whole number, never negative, default `1`), `location_id`, `extra` JSON, `archived`, timestamps (one row per item record).
- **`locations`**: `id`, `name`, nested `parent_id` tree, `description`, `extra` JSON, timestamps. Locations nest at most 32 deep, so the tree stays safe to build and fits the default nesting limit of JSON parsers. Guards reject parent-child cycles and refuse deleting non-empty locations unless the contents are reassigned to a location outside the deleted one, or unlinked (items get `location_id = NULL` and direct child locations move to the deleted location's `parent_id`). Items are never cascade-deleted.
- **`tags` / `item_tags`**: Flat many-to-many tagging.
- **`attachments`**: `id`, `entity_type` (`item` | `location`), `entity_id`, `filename`, `mime_type`, `sha256`, `size_bytes`. Blobs are stored deduplicated on disk by SHA-256 digest with path-traversal checks, in a directory one process at a time holds through a lock file; unlinking a blob requires confirming zero remaining rows reference that `sha256`, and item/location deletes explicitly clean up polymorphic attachment rows in the service layer (since SQLite `FOREIGN KEY` constraints cannot enforce polymorphic targets). `pending_blobs` lists the files that may be on disk without a row, each entered before its file is written or orphaned. A sweep at startup removes temporary files and the pending files no row uses, so it removes no attachment file this database did not record.
- **`extra_field_definitions`**: Per-entity (`item` | `location`) schema for `text`, `integer`, `float`, `boolean`, `date`, `url`, and `choice` (single or multi) with `unit`, `default_value`, `choices`, and `sort_order`. Each entity type has at most 100 fields, a choice field 1 to 100 choices, and a text or URL value at most 4096 characters. A record's `extra` is at most 64 KiB as JSON, checked on create and when a patch changes it. Writes to `extra` refuse unknown keys and values that do not fit; a default is filled in only when a record is created. Starter presets (Purchases, Hardware/SBCs, Consumables) are ordinary item field definitions, added all or none. A field's key and entity type never change; the rest changes only if every stored value still fits. Deleting a field with values is refused, reporting how many records hold one, unless told to discard them.
- **`admin`, `sessions`, `api_keys`**: The Argon2id hash of the one admin password, and the SHA-256 hashes of session tokens and API keys. A key also has a name, a scope and its creation time. None of the three is part of an export.
- **Search**: FTS5 virtual table indexing item `name`, `description`, tag names, and custom-field text and number values. A query is at most 100 characters.
- **Backups**: Lossless `.tar.gz` archive containing `inventory.json` (including `extra_field_definitions`) and `attachments/<sha256>`, plus metadata-only JSON/CSV export and Homebox CSV import.

## API, Auth, and CLI Contract

- **REST API**: Versioned under `/api/v1/*` (`health`, `auth`, `api-keys`, `items` including atomic `POST /api/v1/items/{id}/adjust`, `locations` with tree endpoint, `tags`, `fields`, `attachments`, `search`, `export`/`import`).
- **Requests**: A JSON body is at most 2 MiB, and one not received within a minute gets `408`. An upload is the raw file as the request body, with `?filename=` and its media type in `Content-Type`, at most `--max-upload-bytes` (100 MiB by default). Four uploads run at once (the next gets `503` with `Retry-After`), and a body not received within 5 minutes gets `408`. Its name, type and target are checked before the file is read. A refused write has its body read and dropped, for at most 5 seconds, so the client gets the answer rather than a connection reset. A download sends `nosniff`, and only PNG, JPEG, GIF, WebP and AVIF are `inline`, under their type without parameters; everything else is an `attachment` sent as `application/octet-stream`, the stored type staying in its record. A create answers `201` with a `Location` header, a delete `204`; deleting a field answers `200` with `{"discarded": n}`. An endpoint that takes a query refuses parameters it does not know. Deleting a location takes `?mode=refuse_if_not_empty` (default), `unlink` or `reassign_to` with `target={id}`; deleting a field takes `?mode=refuse_if_used` (default) or `discard_values`. `POST /api/v1/fields/presets` takes `{"preset": "hardware"}` as JSON, so a cross-site form cannot send it.
- **Updates**: `PATCH` follows JSON Merge Patch (RFC 7396): a member left out is unchanged, so editing an item never undoes a concurrent quantity adjustment. `null` clears a location or parent and, inside `extra`, removes one key of a defined field (clearing an undefined one is an error); elsewhere it is an error, as is an unknown member.
- **Paging**: Lists of items, search results, locations, tags and attachments take `limit` (1 to 200, default 50) and `offset` (default 0) and report the `total`; a value out of range is refused, not clamped. Fields, the location tree and an item's tags are not paged. The item list and search leave out archived items unless `archived` is `include` or `only`.
- **Errors**: RFC 9457 `application/problem+json` with a stable snake_case `code`, also for an unknown path or method under `/api`. A `500` carries no cause; the server logs it.
- **OpenAPI**: `prince-inventory openapi` prints the OpenAPI 3.1 JSON without opening a database or creating a file, with no API browser UI served, for generating TypeScript types/client in `web/`.
- **Authentication**: Every route under `/api` is closed unless listed as public; see [Authentication](#authentication).
- **Cross-site requests**: One that may change something is refused with `403` when a browser sends it for another origin (`Sec-Fetch-Site`, else `Origin` against `Host`), signing in included.
- **CLI contract (`pinv`)**: Global `--json`, `--dry-run`, `--yes`, `--url` / `PINV_URL`, and `PINV_TOKEN` / `--token-file` (avoiding raw token arguments on argv so secrets do not leak into process lists, shell history, or agent logs). Stable exit codes: `0` success, `1` general error, `2` usage/validation, `3` not found, `4` auth/network. Ships with a bundled `SKILL.md` describing schema discovery (`pinv field list --json`) and safe mutation patterns.

## Authentication

One admin password signs in browsers; API keys sign in `pinv` and automation.

**Approach**: one gate in front of `/api` turns a session cookie or a bearer key into a caller, before the body is read or an upload slot is taken. `password-auth` (RustCrypto) hashes the password with Argon2id. `axum-login` with `tower-sessions` was the alternative: its SQLite store keeps session IDs unhashed, so a copied database would hold working sessions, and API keys and scopes would still need a second path.

**Access levels**: each route is registered under exactly one, so none can be added without choosing.

| Level | Routes | Who |
| --- | --- | --- |
| public | `GET health`, `GET auth/session`, `POST auth/setup`, `POST auth/login` | anyone |
| `read` | every `GET` not listed in another row, export | session, any key |
| `write` | create, change and delete items, locations, tags and attachments | session, `write` or `manage` key |
| `manage` | create, change and delete custom fields, apply presets, import | session, `manage` key |
| admin | `POST auth/logout`, `GET` and `POST api-keys`, `DELETE api-keys/{id}` | session only |

- **Scopes**: A key has one scope, and each includes the one before it. Scopes are not per resource, so an attachment and its content always need the same scope as its item or location.
- **Refusals**: `401` (`unauthenticated`, with `WWW-Authenticate: Bearer`) without a valid session or key, for an unknown path or method under `/api` too; `403` (`insufficient_scope`) when the key's scope is too low, or for any key on an `admin` route. A wrong password or setup token is a `401` with its own code, `wrong_password` or `wrong_setup_token`, so the web app can tell it from an ended session. A request with a `Bearer` token is judged by that alone, never by its cookie; other `Authorization` schemes, as a proxy may add, are ignored. Public routes answer whatever key or cookie comes with the request. A write asks for the caller again once its body has arrived, so a request held open does not outlive a reset or a revoked key. A change in the few milliseconds between that check and the write is accepted.
- **First run**: While no password is set, `PRINCE_INVENTORY_ADMIN_PASSWORD` sets it at startup. It is read from the environment only, not a command-line option, which would show it in process lists and `--help`. Without it, the server prints a random 256-bit setup token to standard error, whatever the log level, new at each start and kept only in memory. `POST auth/setup` takes the token with the new password and signs the browser in. Once a password is set, the variable is ignored and setup answers `409` (`already_set_up`); until then, signing in answers `409` (`setup_required`). Neither takes a turn.
- **Passwords**: 12 characters to 1024 bytes; one outside that in the variable stops the server from starting. `prince-inventory reset-password` reads the new one from the terminal, or as one line of standard input without its line ending, never from an argument. It works while the server runs and refuses a database that does not exist. It ends every session and lists the names of the API keys, which stay valid. It is also how a password is changed, so the API has no route for that.
- **Guessing**: Passwords and setup tokens are checked one at a time, and a wrong one holds its turn for a second. Setup and sign-in take bodies of at most 8 KiB, since they stay in memory while they queue. The check and the wait run to their end in a task of their own, also when the client hangs up, or hanging up would skip the wait. A request that waits 5 seconds for its turn gets `503` (`busy`). At most five are being checked or waiting, and another gets that answer at once, so clients that hang up cannot pile up work. Someone who keeps sending wrong passwords can therefore keep sign-in and setup at `503` while they do; sessions and API keys keep working. That is accepted: a limit per address does not help behind a proxy, where all clients share one.
- **Sessions**: A random 256-bit token in the cookie `pinv_session` (`Path=/api`, `HttpOnly`, `SameSite=Lax`), valid for 30 days from signing in. The cookie is `Secure` when the `Origin` of the sign-in or setup request is `https`, which holds behind a TLS proxy too. Signing out deletes the session on the server and clears the cookie; signing in deletes expired ones. Browsers share cookies between the ports of a host, so the server should have a host name of its own.
- **API keys**: `pinv_` and a random 256-bit token, shown once. Names are unique and follow the rules for item names. Keys do not expire; revoking one deletes it. A key is created only while the session asking for it is still valid, so one that `reset-password` ended leaves none behind.
- **`GET auth/session`** answers `{"state": …}` with `setup_required`, `signed_out` or `signed_in`, for the web app to choose its first page. Only a session counts as signed in, not an API key.
- **Host names**: A request is refused with `403` (`unknown_host`) unless its `Host`, without the port, is `localhost`, an IP address, which DNS rebinding cannot use, or the host of a `--public-url` (`PRINCE_INVENTORY_PUBLIC_URL`, several separated by commas).
- **Headers**: API answers and downloads carry `Cache-Control: no-store`. Every answer carries `nosniff` and the policy `default-src 'self'; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'`; Astryx adds `<style>` elements at runtime and takes no nonce. The web app's files are public, since the sign-in page is one of them; they hold no data.
- **Files**: The database is created with mode `0600` before SQLite opens it, which gives `-wal` and `-shm` the same. The modes of existing files are corrected at startup, and the server does not start if that fails. A restored database brings back the password, sessions and keys it held, so reset the password and check the keys after restoring one.
- **OpenAPI**: The document describes both ways to sign in and, for each operation, the scope it needs.

## Connections

The server accepts connections itself, on `hyper`, because `axum::serve` cannot set a time limit for request headers. It speaks HTTP/1.1 without TLS, so it listens on `127.0.0.1` unless told otherwise.

- **Headers**: A connection is closed when the head of a request has not arrived within 30 seconds, counted from opening it or from the end of the request before.
- **Responses**: A connection is closed when the system takes nothing more of a response for 2 minutes. It takes more only once the client has made room for a good part of the send buffer, so a client reading a few kilobytes a second can be cut off too. The limit is on writes to the socket, since a limit on the response body does not run while the socket is full.
- **Number**: At most 256 are open; the next ones wait to be accepted. That assumes the process may open 1024 files, which is more than macOS allows by default. Someone who keeps opening connections can therefore keep others waiting. That is accepted, for the same reason as with wrong passwords: behind a proxy all clients share one address.
- **Stopping**: On `SIGTERM` or Ctrl+C the server stops accepting and gives open requests 5 seconds to finish, within the 10 that container runtimes wait before they kill it. It then closes what is left, an upload or download included.

## Milestones

| Milestone | Scope |
| --- | --- |
| **M1: Foundation** | Repo scaffold, Astryx SPA scaffold, CI, SQLite schema, migrations, FTS5, attachment storage, shared service layer |
| **M2: Custom Fields, API & CLI** | Typed custom fields registry, `/api/v1/*` REST API + OpenAPI 3.1, auth & API keys, `pinv` CLI + `SKILL.md` |
| **M3: Web UI** | Astryx SPA browsing/search/tree views, dynamic typed forms, custom-field Settings editor, API key UI, attachment previews |
| **M4: Portability & Release** | Lossless `.tar.gz` export/import, JSON/CSV export, Homebox CSV importer, multi-arch container image, release binaries |
| **M5: Post-v1 Roadmap** | QR labels/scanning, OIDC/header SSO, optional built-in MCP server, Rust desktop app, native SwiftUI iOS companion |
