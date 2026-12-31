# PrinceInventory — Design

## Overview and Goals

PrinceInventory is a self-hosted, single-household inventory system built in Rust with SQLite storage, an optional embedded React SPA, and a standalone CLI (`pinv`). It keeps the database schema minimal and lets users define typed custom fields for tools, hardware, single-board computers, purchases, and consumables.

- **Single-binary deployment**: One Rust server binary (`prince-inventory`) serves the REST API, SQLite storage, and (when built with `--features embed-web`) the compiled React SPA.
- **Minimal core + typed custom fields**: Core tables store identity, quantity, location hierarchy, tags, comments, and content-addressed attachments; domain-specific attributes live in Spoolman-style typed custom field definitions (`extra_field_definitions`).
- **Shared Rust core**: Domain models, validation, and the typed HTTP client live in library crates reused across the server, CLI, and future native clients.
- **CLI-first AI harness interface**: `pinv` provides deterministic `--json`, `--dry-run`, `--yes`, and exit-code contracts so both humans and CLI-based AI agents can inspect schemas and manage inventory safely.
- **Lossless portability**: Full-fidelity `.tar.gz` archives preserve items, nested locations, tags, custom-field schemas/values, comments, and attachment bytes.

## Non-Goals (v0.1)

- Multi-tenant SaaS, user teams, or roles or permissions beyond people who all have the same access, and scoped API keys.
- Enterprise procurement, ERP, accounting, or depreciation ledgers.
- OIDC/reverse-proxy SSO, desktop GUI, and mobile companion apps (tracked on milestone `M5: Post-v1 Roadmap`).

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
- **`web/`**: React 19 + TypeScript + Vite SPA styled exclusively with Astryx (`@astryxdesign/core`, `@astryxdesign/theme-neutral`, and `@astryxdesign/cli`, pinned lockstep). The theme in `web/src/themes/prince-inventory` extends neutral with colours from the logo's purple `#7c5ce6` and ink `#16161d`, in light and dark; its `.css`, `.js` and `.d.ts` files are built from the `.ts` source and committed. No Tailwind and no `@stylexjs/unplugin` unless custom StyleX overrides are added later.

## Data Model and Storage

SQLite runs with `WAL` journal mode, `foreign_keys = ON`, and a connection `busy_timeout`. Item, location, tag, attachment and comment IDs are integers, never reused. Item and location descriptions and comment bodies are at most 16384 characters. Core tables:

- **`items`**: `id`, `name`, `description`, `quantity` (a whole number, never negative, default `1`), `location_id`, `extra` JSON, `archived`, `picture` (a [picture library](pictures.md) id, or `NULL`), timestamps (one row per item record). An item's pictures are its inline-image attachments (`image/png`, `image/jpeg`, `image/gif`, `image/webp`, `image/avif`), ordered by `position`, those without one last, then by ID. API reads return them as a derived `image_ids`, at most 1000, and the first as `primary_image_id`, or `null`. A photo wins: `picture` stands in only while there is none. Both are derived on read and not stored; archive exports always write `[]` and `null` and restores ignore them.
- **`locations`**: `id`, `name`, nested `parent_id` tree, `description`, `extra` JSON, timestamps (plus derived `primary_image_id`, their lowest-ID inline-image attachment). Locations nest at most 32 deep, so the tree stays safe to build and fits the default nesting limit of JSON parsers. Guards reject parent-child cycles and refuse deleting non-empty locations unless the contents are reassigned to a location outside the deleted one, or unlinked (items get `location_id = NULL` and direct child locations move to the deleted location's `parent_id`). Items are never cascade-deleted.
- **`tags` / `item_tags`**: Flat many-to-many tagging.
- **`attachments`**: `id`, `entity_type` (`item` | `location`), `entity_id`, `filename`, `mime_type`, `sha256`, `size_bytes`. A file name cannot hold the characters that reorder text (U+202A to U+202E and U+2066 to U+2069), which can make an `.exe` look like a `.pdf`. Blobs are stored deduplicated on disk by SHA-256 digest with path-traversal checks, in a directory one process at a time holds through a lock file. An upload of content that is stored already writes the file again, so uploading a damaged file once more mends it; unlinking a blob requires confirming zero remaining rows reference that `sha256`, and item/location deletes explicitly clean up polymorphic attachment rows in the service layer (since SQLite `FOREIGN KEY` constraints cannot enforce polymorphic targets). On-demand WebP thumbnails are cached under `<attachments_dir>/.thumbnails/v1/<sha256>/<size>.webp` (plus `.orig` markers for deterministic original-file fallbacks, written atomically with `0700`/`0600` permissions on Unix), removed whenever a blob is unlinked or replaced, excluded from archive exports, and neither removed nor counted as unknown by the startup sweep (which still removes leftover `.thumb-*.tmp` temporary files). `pending_blobs` lists the files that may be on disk without a row, each entered before its file is written or orphaned. A sweep at startup removes temporary files and the pending files no row uses, so it removes no attachment file this database did not record. It also warns, with a count, of files that attachments name and the directory lacks, and of files there that the database does not know, either of which can mean the wrong directory. `position` (nullable) is an image's place among its item's pictures; a new upload has none, so it goes last.
- **`comments`**: `id`, `entity_type` (`item` | `location`), `entity_id`, `body` (non-blank trimmed text, at most 16384 characters), `created_at`, `updated_at`, `author_id`. A comment's author is the person whose session or API key added it, and an edit by someone else does not change that. It is read as `author` (`id`, `name`, `removed`), or `null` when none is known, such as from an older archive or a key without an owner. The web app and `pinv comment list` show the name after the time, with `(removed)` for a removed person. Comments from before authors were recorded belong to the first person, if there was one. Polymorphic rows are cleaned up when their parent item or location is deleted, both in the service delete transaction and by `AFTER DELETE` triggers as defense-in-depth.
- **`extra_field_definitions`**: Per-entity (`item` | `location`) schema for `text`, `integer`, `float`, `boolean`, `date`, `url`, and `choice` (single or multi) with `unit`, `default_value`, `choices`, and `sort_order`. Each entity type has at most 100 fields, a choice field 1 to 100 choices, and a text or URL value at most 4096 characters. A record's `extra` is at most 64 KiB as JSON, checked on create and when a patch changes it. Writes to `extra` refuse unknown keys and values that do not fit; a default is filled in only when a record is created. Starter presets (Purchases, Product, Hardware/SBCs, Consumables) are ordinary item field definitions, added all or none. A field's key and entity type never change; the rest changes only if every stored value still fits. Deleting a field with values is refused, reporting how many records hold one, unless told to discard them.
- **`users`, `sessions`, `api_keys`**: `users` holds one person, the one first-run setup made, with their name, the Argon2id hash of the password and the passkey user ID; `sessions` and `api_keys` hold the SHA-256 hashes of session tokens and API keys. A key also has a name, a scope and its creation time. Every session and passkey belongs to a person, and so do codes and recovery codes; a key belongs to whoever created it, and its owner may be empty. None of the three is part of an export.
- **`codes`, `recovery_codes`**: While a person's codes are on, their row of `codes` holds the unhashed secret, the step of the last code used and the count of wrong ones in a row; `recovery_codes` holds SHA-256 hashes. Neither is part of an export.
- **`passkeys`**: Name, host name, credential ID, WebAuthn credential JSON, counter, creation time and last-use time. Not part of an export.
- **Search**: FTS5 virtual table indexing item `name`, `description`, tag names, custom-field text and number values, and item comment bodies. Items with a match in their name come first, then matches in tags or custom fields, then the best match by weighted BM25 (`name > tags > field_values > description > comments`), so a long comment log does not bury an item. A query is at most 100 characters.
- **Backups**: See [Export and import](#export-and-import).
- **Copy before an upgrade**: Before the server, or `reset-password`, applies a migration to a database an earlier version set up, it copies the database with [`VACUUM INTO`](https://www.sqlite.org/lang_vacuum.html) to `<database>.before-NNNN`, `NNNN` being the first pending migration. The copy is written under a temporary name and renamed, is readable by its owner only, and if it fails the server does not start: an automatic updater then leaves it down, which is better than an upgrade with no way back. 3 copies are kept, the new one among them; those numbered above it, left by going back to an older one, are deleted first. A plain file copy would miss what is in the write-ahead log, and an archive export of the new version cannot be restored by the old one. Attachment files are not copied. A lock on `<database>.upgrade-lock`, held over copy and migration, keeps a second process from doing either at the same time.

## API, Auth, and CLI Contract

- **REST API**: Versioned under `/api/v1/*` (`health`, `auth`, `api-keys`, `items` including atomic `POST /api/v1/items/{id}/adjust`, `locations` with tree endpoint, `tags`, `fields`, `attachments`, `comments`, `search`, `export`, `import`, `pictures`, and `mcp`, see [AI clients](#ai-clients-mcp)).
- **Requests**: A JSON body is at most 2 MiB, and one not received within a minute gets `408`. An upload is the raw file as the request body, with `?filename=` and its media type in `Content-Type`, at most `--max-upload-bytes` (100 MiB by default). Four uploads run at once (the next gets `503` with `Retry-After`), and a body not received within 5 minutes gets `408`. Its name, type and target are checked before the file is read. A refused write has its body read and dropped, for at most 5 seconds, so the client gets the answer rather than a connection reset. A download sends `nosniff`, and only PNG, JPEG, GIF, WebP, AVIF and PDF are `inline`, under their type without parameters; everything else is an `attachment` sent as `application/octet-stream`, the stored type staying in its record. A create answers `201` with a `Location` header, a delete `204`; deleting a field answers `200` with `{"discarded": n}`. An endpoint that takes a query refuses parameters it does not know. Deleting a location takes `?mode=refuse_if_not_empty` (default), `unlink` or `reassign_to` with `target={id}`; deleting a field takes `?mode=refuse_if_used` (default) or `discard_values`. `PUT /api/v1/fields/{entity_type}` takes `{"keys": […]}`, every field of the entity type in its new order, and answers `409` when one is missing, unknown or named twice. `POST /api/v1/fields/presets` takes `{"preset": "hardware"}` as JSON, so a cross-site form cannot send it.
- **Thumbnails**: `GET /api/v1/attachments/{id}/thumbnail?size=sm|md|lg` generates and caches WebP thumbnails bounded to 128, 480 (default), or 1200 px on the longest edge using pure-Rust decoding (`image` and `image-webp`), SIMD Lanczos3 downscaling (`fast_image_resize`), and pure-Rust WebP encoding (`webp-lossy` with VP8L-compressed alpha). Non-image attachments answer `422` (`not_an_image`). Decoding enforces strict bounds (at most 12,000×12,000 px, 36,000,000 total pixels, 256 MiB decoded output allocation, and 1 MiB each for EXIF and ICC metadata). EXIF orientation is applied after resizing, and an image is never upscaled. Concurrent requests for the same `(sha256, size)` share one job (single-flight). At most 4 jobs run in parallel and 64 are queued or running; beyond that the answer is `503` (`busy`) with `Retry-After`. A queued job whose callers have all disconnected is skipped. Generated WebP thumbnails convert embedded ICC colour profiles to sRGB (`moxcms`) and strip EXIF, GPS, XMP, and text metadata. Original-byte fallbacks (AVIF, animated PNG/GIF/WebP, undecodable/over-limit inputs, colour profiles that cannot be converted, or cache read/write errors) serve the original blob unmodified rather than returning `500`, caching a `.orig` marker for deterministic decode fallbacks so repeat requests do not re-parse them. For `ETag` and `Cache-Control`, see [Authentication](#authentication), "Headers".
- **Updates**: `PATCH` follows JSON Merge Patch (RFC 7396): a member left out is unchanged, so editing an item never undoes a concurrent quantity adjustment. `null` clears a location, parent or picture and, inside `extra`, removes one key of a defined field (clearing an undefined one is an error); elsewhere it is an error, as is an unknown member. On items, `picture_attachment_ids` puts the named images first, in that order, and takes the item's other images out of the order; `[]` clears it, and `null` is an error, as for `tag_ids`. It names at most 1000 inline images attached to that item, each once, so a create cannot set it. `tag_ids` sets the item's tags on create and replaces them atomically on `PATCH` within the same transaction, so an unknown tag ID rolls back the whole write.
- **Paging**: Lists of items, search results, locations, tags, attachments and comments take `limit` (1 to 200, default 50) and `offset` (default 0) and report the `total`; a value out of range is refused, not clamped. Attachments and comments are ordered oldest first. Fields, field values, tag counts, the location tree, pictures and an item's tags are not paged. The item list starts with the newest item, so one just added is on the first page. The item list and search leave out archived items unless `archived` is `include` or `only`.
- **Field values and tag counts**: `GET /api/v1/fields/{entity_type}/{key}/values` returns distinct non-empty stored values with their record counts, sorted by `count DESC, LOWER(value) ASC`, exploding multi-choice arrays and formatting booleans as `"true"` / `"false"`. Item fields exclude archived items by default and take the same `archived`, `location`, `nested`, `tag`, `tag_mode`, `field`, `field_min`, `field_max` and `q` filters as item lists and search; location fields refuse item filters with `422`, and a missing field answers `404`. `GET /api/v1/tags/counts` takes the same item filters and returns tags with at least one matching item, sorted by `count DESC`, then by name ignoring case.
- **Filters**: The item list, search, item field values and tag counts take the same filters. Different filter types combine with AND, and the `total` of the item list and search counts the matches.
  - `location={id}` keeps the items in that location, and with `nested=true` also those in locations inside it. `nested` without `location` is refused.
  - `tag={id}` keeps the items with that tag. Repeated `tag` parameters combine with AND by default (`tag_mode=all`) or OR when `tag_mode=any` is given.
  - `field={key}={value}`, URL-encoded as `field=voltage%3D12`, keeps the items whose custom field has that value, the text being read as the field's type says. A key cannot hold `=`, so the first one ends it and the value may hold more. The match is exact, upper and lower case included: words inside a text are for the search to find. A field that takes several choices matches when the value is among them. Repeated values for the same key combine with OR; different keys combine with AND.
  - `field_min={key}={number}` and `field_max={key}={number}`, both repeatable, keep the items whose `integer` or `float` field is at least or at most that number, bounds included. An integer field takes a fractional bound too. An item without a value does not match, and every bound has to hold, so a minimum above the maximum matches nothing. A bound with a decimal point or an exponent is read as a 64-bit float, a whole number exactly as far as 64 bits reach.
  - An undefined field, a bound on a field of another type, a bound that is not a finite number, or a value the field could not hold, such as a choice it does not list, answers `422`. A location or tag that does not exist answers `404`, not an empty list, which would read as an empty drawer. At most 20 each of `tag`, `field`, `field_min` and `field_max` are taken.
  - One `field` parameter with the key inside was chosen over one parameter per key, such as `field.voltage=12`: OpenAPI can describe it, and a misspelt parameter is still refused.
  - Left out until something needs them: ranges of dates, and items without a location, tag or value.
- **Errors**: RFC 9457 `application/problem+json` with a stable snake_case `code`, also for an unknown path or method under `/api`. A `500` carries no cause; the server logs it. An answer is not logged for its status alone, since a stranger can get `503` at will and would fill the log.
- **OpenAPI**: `prince-inventory openapi` prints the OpenAPI 3.1 JSON without opening a database or creating a file, with no API browser UI served, from which the client in `web/` is generated; see [Web app](#web-app).
- **Authentication**: Every route under `/api` is closed unless listed as public; see [Authentication](#authentication).
- **Cross-site requests**: One that may change something, or starts an export, is refused with `403` when a browser sends it for another origin (`Sec-Fetch-Site`, else `Origin` against `Host`), signing in included.
- **CLI contract (`pinv`)**: See [Command line](#command-line).

## Authentication

One person signs in browsers, with a passkey or with a password and, once turned on, a code; API keys sign in `pinv` and automation.

**Approach**: one gate in front of `/api` turns a session cookie or a bearer key into a caller, before the body is read or an upload slot is taken. `password-auth` (RustCrypto) hashes the password with Argon2id. `axum-login` with `tower-sessions` was the alternative: its SQLite store keeps session IDs unhashed, so a copied database would hold working sessions, and API keys and scopes would still need a second path.

**Access levels**: each route is registered under exactly one, so none can be added without choosing.

| Level | Routes | Who |
| --- | --- | --- |
| public | `GET health`, `GET auth/session`, `POST auth/setup`, `POST auth/login`, `POST auth/login/passkey/start`, `POST auth/login/passkey` | anyone |
| `read` | every `GET` not listed in another row, export | session, any key |
| `write` | create, change and delete items, locations, tags, attachments and comments | session, `write` or `manage` key |
| `manage` | create, change and delete custom fields, apply presets, import | session, `manage` key |
| admin | `POST auth/logout`, `GET` and `POST api-keys`, `DELETE api-keys/{id}`, everything under `auth/codes` and `auth/passkeys` | session only |
| any key | `POST mcp` | any key, not a session |

- **Scopes**: A key has one scope, and each includes the one before it. Scopes are not per resource, so an attachment and its content always need the same scope as its item or location.
- **Refusals**: `401` (`unauthenticated`, with `WWW-Authenticate: Bearer`) without a valid session or key, for an unknown path or method under `/api` too, and for a session on the `any key` route; `403` (`insufficient_scope`) when the key's scope is too low, or for any key on an `admin` route. A wrong password or setup token is a `401` with its own code, `wrong_password` or `wrong_setup_token`, as are `code_required`, `wrong_code`, `codes_locked` and `passkey_refused` (see [codes and passkeys](#codes-and-passkeys)), so the web app can tell them from an ended session. A request with a `Bearer` token is judged by that alone, never by its cookie; other `Authorization` schemes, as a proxy may add, are ignored. Public routes answer whatever key or cookie comes with the request. A write asks for the caller again once its body has arrived, so a request held open does not outlive a reset or a revoked key. A change in the few milliseconds between that check and the write is accepted.
- **First run**: While no password is set, `PRINCE_INVENTORY_ADMIN_PASSWORD` makes a person named `admin` with that password at startup. It is read from the environment only, not a command-line option, which would show it in process lists and `--help`. Without it, the server prints a random 256-bit setup token to standard error, whatever the log level, new at each start and kept only in memory. `POST auth/setup` takes the token with a name and the new password, makes the first person and signs the browser in. The name follows the rules for item names. Once a password is set, the variable is ignored and setup answers `409` (`already_set_up`); until then, signing in answers `409` (`setup_required`). Neither takes a turn.
- **Passwords**: 12 characters to 1024 bytes; one outside that in the variable stops the server from starting. `prince-inventory reset-password` reads the new one from the terminal, or as one line of standard input without its line ending, never from an argument. It works while the server runs and refuses a database that does not exist. It ends every session, turns codes off, removes every passkey and lists the names of the API keys, which stay valid. It is also how a password is changed, so the API has no route for that.
- **Guessing**: Passwords and setup tokens are checked one at a time, and a wrong one holds its turn for a second. Setup and sign-in take bodies of at most 8 KiB, since they stay in memory while they queue. The check and the wait run to their end in a task of their own, also when the client hangs up, or hanging up would skip the wait. A request that waits 5 seconds for its turn gets `503` (`busy`). At most five are being checked or waiting, and another gets that answer at once, so clients that hang up cannot pile up work. Someone who keeps sending wrong passwords can therefore keep signing in, setup and changes to how to sign in at `503` while they do; passkeys, sessions and API keys keep working. That is accepted: a limit per address does not help behind a proxy, where all clients share one.
- **Security log**: A wrong password, code or setup token is a warning, as is a code sent while codes are locked, written only while that guess holds its turn, so a stranger gets about one a second into the log, and a `503` writes nothing. Each sign-in, the first password and each API key created or revoked are logged, a key with its name, escaped onto one line, and its scope, as are codes turned on or off and new recovery codes. No password, code or token is written.
- **Sessions**: A random 256-bit token in the cookie `pinv_session` (`Path=/api`, `HttpOnly`, `SameSite=Lax`), valid for 30 days from signing in. The cookie is `Secure` when the `Origin` of the request that sets it, such as a sign-in or setup, is `https`, which holds behind a TLS proxy too. Signing out deletes the session on the server and clears the cookie; signing in deletes expired ones. Browsers share cookies between the ports of a host, so the server should have a host name of its own.
- **API keys**: `pinv_` and a random 256-bit token, shown once. A key belongs to the person who created it, and every session lists and revokes every key. Names are unique and follow the rules for item names. Keys do not expire; revoking one deletes it. A key is created only while the session asking for it is still valid, so one that `reset-password` ended leaves none behind.
- **`GET auth/session`** answers `{"state": …, "passkeys": …, "person": …}`, for the web app to choose its first page. The state is `setup_required`, `signed_out` or `signed_in`, `passkeys` says whether one can sign in at this `Host`, and `person` is the signed-in person's `{id, name}`, or `null`. Only a session counts as signed in, not an API key.
- **Host names**: A request is refused with `403` (`unknown_host`) unless its `Host`, without the port, is `localhost`, an IP address, which DNS rebinding cannot use, or the host of a `--public-url` (`PRINCE_INVENTORY_PUBLIC_URL`, several separated by commas).
- **Headers**: API answers and full downloads carry `Cache-Control: no-store`. Generated thumbnails (`GET /api/v1/attachments/{id}/thumbnail`) instead send `Cache-Control: private, no-cache` and a strong versioned `ETag` (`"<version>-<sha256>-<size>"`, currently `v1`), answering `304 Not Modified` on a matching `If-None-Match` only after authentication succeeds, so browsers revalidate session validity while avoiding redundant transfers. Changing how thumbnails are made, or which images get one (since `.orig` fallback markers are cached there too), needs a new `THUMBNAILS_VERSION`, which makes both the disk cache and browsers fetch new ones; an original file sent in place of a thumbnail keeps `no-store` and has no `ETag`. Every answer carries `nosniff` and the policy `default-src 'self'; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; img-src 'self' blob:`; Astryx adds `<style>` elements at runtime and takes no nonce, and the item form previews a chosen photo from a `blob:` URL. The web app's files are public, since the sign-in page is one of them; they hold no data.
- **Files**: The database is created with mode `0600` before SQLite opens it, which gives `-wal` and `-shm` the same. The modes of existing files are corrected at startup, and the server does not start if that fails. A restored database brings back the password, sessions, codes, passkeys and keys it held, removed ones too, so reset the password and check the keys after restoring one.
- **OpenAPI**: The document describes the session cookie and the API key and, for each operation, the scope it needs.

### Codes and passkeys

A code from an authenticator app is a second step after the password. A passkey replaces both: the device has it, and unlocks it with a fingerprint, a face or a PIN. A fake site can trick someone out of a password and a code, but a passkey works only at the address it was made for. While codes are off, the password alone still signs in, also when there are passkeys, so the settings page advises turning codes on too.

**Libraries**: [`webauthn-rs`](https://github.com/kanidm/webauthn-rs) checks passkeys and always asks the device to verify its user. It is MPL-2.0, which asks for its source to stay available, not for this project's license to change. [`totp-rs`](https://github.com/constantoine/totp-rs) checks codes. Neither needs a C library. The browser's own functions read and write the JSON of a passkey, so the web app needs no library. Leaving both to an identity provider was the alternative (#12), but a household would have to run one.

| Route | Does |
| --- | --- |
| `POST auth/login` | takes `code` beside `password` |
| `POST api-keys` | takes `password`, and `code` while codes are on |
| `POST auth/login/passkey/start`, `POST auth/login/passkey` | sign in with a passkey |
| `GET auth/codes` | whether codes are on, and how many recovery codes are left |
| `POST auth/codes/start`, `POST auth/codes` | make a secret, and turn codes on with a first code from it |
| `POST auth/codes/recovery` | replaces the recovery codes; `409` while codes are off |
| `POST auth/codes/off` | turns codes off |
| `POST auth/passkeys/start`, `POST auth/passkeys` | add a passkey |
| `GET auth/passkeys`, `DELETE auth/passkeys/{id}` | list the passkeys, remove one |

**Changes to how to sign in**

- **They take the person's password again**, and a code while their codes are on, so that a browser left open, or a stolen session, cannot add a way in. That covers starting codes, new recovery codes, turning codes off, starting to add a passkey and creating an API key. The request that stores the passkey takes only the session and the challenge. Removing a passkey and revoking a key take the session only, since they open nothing; the transaction that deletes still checks that the session stands and its person can sign in.
- **The turn, the wait and the limits** are those of signing in, and so is the body limit of 8 KiB. The session is checked again once the turn has come, and the transaction that writes checks that it still stands and its person can still sign in: has a password and is not removed.
- **Turning codes on, and removing a passkey, end every session of that person**, and this browser gets a new one, which ends when the old one would have. Its cookie is `Secure` by the same rule as at sign-in. A thief may have a copy of its cookie, and a lost phone may still be signed in.
- **Turning codes on** answers with the recovery codes, and with the names of that person's passkeys and API keys that still work, for the page to ask about any that are unknown. Someone who knew the password may have added one.

**Codes**

- **Form**: RFC 6238 with what every authenticator app supports: SHA-1, 6 digits, 30 seconds. The code before and the one after count too, for clocks that differ.
- **A code works once**: the step of the last one used is stored, and only a later one is taken. An earlier one that would still be in time is a `wrong_code` that does not count towards the limit, since it is most often the person's own.
- **Signing in with codes on**: the right password without a code answers `401` (`code_required`), and the web app then asks for one. That tells someone who guessed the password that it is right; they still need the code. A wrong code is a `401` (`wrong_code`) and holds its turn for a second, as a wrong password does.
- **Guessing**: Three of a million codes are right at any time, so one guess a second would succeed within days. After 10 wrong codes in a row for one person, wherever they are asked for, the server takes none (`401`, `codes_locked`, which holds its turn too) until a recovery code or a passkey signs in, codes are turned off or on again with a new secret, or the password is reset. A recovery code used for a change works while locked, resets the count only when not locked, and does not unlock codes. The count is stored, so a restart does not clear it. Only someone with the right password gets that far, so a stranger cannot lock the person out, and the log says that the password is known.
- **Recovery codes**: 10 codes of 80 random bits in base32, shown once, in groups. Each works once in place of a code, wherever one is asked for, also while codes are locked. Case, spaces and hyphens do not matter. A wrong one holds its turn and does not count towards the limit. They are stored as SHA-256, like tokens. What is given as a code is one from the app if it is six digits, spaces and hyphens aside, and only those count towards the limit; anything else is compared with the recovery codes.
- **A new secret** waits in memory for 5 minutes, for the session that asked. The one in use, and its recovery codes, stay until a first code from the new one is right. That code counts as used. A first code for a new secret is checked while codes are locked too, takes no password, a wrong one is not counted, and without a waiting secret the answer is `409` (`codes_not_started`).
- **The secret** is stored as it is, since the server must compute with it. A copy of the database therefore gives the codes away, but not the password.

**Passkeys**

- **Where they work**: at an `https` public URL, and at `localhost`. Browsers have none for IP addresses or plain `http`. The origin of the request must be that public URL, port included; at `localhost` any port will do, since the server cannot know a mapped one. A passkey belongs to the host name it was made at, which is stored with it, and only those of the host in use are taken. After a change of address the password still works.
- **Challenges** are kept in memory, for 5 minutes, each for one use and known by a random ID. At most 4096 are open for signing in, and a new one takes the place of the oldest, so a stranger who keeps asking can get in the way of passkeys, as with passwords. A session has one for adding a passkey, the newest.
- **Nothing outlives a removal or a reset**: the transaction that starts a session requires that the passkey is still stored, that its person can still sign in and that the counter is above the stored one, unless both are 0, and saves its counter and last use. The one that adds a passkey requires the session that asked. The library checks a copy of the passkey made with the challenge, and `reset-password` is another process, so neither would notice by itself.
- **What a stranger sees**: whether there are passkeys for the host, how many, and their credential IDs, which open nothing. Hiding them needs passkeys that the device can find by itself, for which security keys have few places.
- **Names** are unique among a person's passkeys and follow the rules for item names. At most 20 are kept for each person. Both are checked before the browser is asked to make one, and again when it is stored.
- **The device's own list** shows the passkey under the person's name at PrinceInventory. A person's passkeys all have the same random user ID, stored with their password, and a device is kept from making a second one only for the same person.
- **Limits**: both sign-in requests take at most 8 KiB. They take no turn, so that wrong passwords cannot block them. An answer whose challenge is unknown or used is refused before any signature is checked.
- **A refused passkey** is a `401` (`passkey_refused`), whatever the reason.

**Starting a session** is one transaction. With a password, it checks that the person can still sign in and the password is still the one given, that codes are still off when no code was given, and that the code or recovery code can still be used, and uses it up. With a passkey, it checks that the passkey is still stored, that its person can still sign in and that the counter is above the stored one, unless both are 0. So a sign-in that began before a change does not get past it.

**Security log**: also codes turned on, off or locked, wrong codes, recovery codes used and made, and passkeys added, removed and used. A refused passkey is not logged, since a stranger can cause one at will, except when a signed answer's counter did not rise although it or the stored one is above 0 (which requires the passkey's private key and may mean a copied one; synced passkeys always send 0, which is accepted), and the messages of `webauthn-rs`, which quote what was sent, are off by default. No code, secret or challenge is written.

**Lost everything**: `prince-inventory reset-password`. It needs access to the server, as before. Removing codes and passkeys with it keeps recovery to one command, and shuts out whoever added one of theirs.

**Left out**: turning the password off, since a lost device would then need the server; remembering a browser, since a session lasts 30 days; codes by text message or mail.

## Connections

The server accepts connections itself, on `hyper`, because `axum::serve` cannot set a time limit for request headers. It speaks HTTP/1.1 without TLS, so it listens on `127.0.0.1` unless told otherwise.

- **Headers**: A connection is closed when the head of a request has not arrived within 30 seconds, counted from opening it or from the end of the request before.
- **Responses**: A connection is closed when the system takes nothing more of a response for 2 minutes. It takes more only once the client has made room for a good part of the send buffer, so a client reading a few kilobytes a second can be cut off too. The limit is on writes to the socket, since a limit on the response body does not run while the socket is full.
- **Number**: At most 256 are open; the next ones wait to be accepted. That assumes the process may open 1024 files, which is more than macOS allows by default. Someone who keeps opening connections can therefore keep others waiting. That is accepted, for the same reason as with wrong passwords: behind a proxy all clients share one address.
- **Stopping**: On `SIGTERM` or Ctrl+C the server stops accepting and gives open requests 5 seconds to finish, within the 10 that container runtimes wait before they kill it. It then closes what is left, an upload or download included.

## Command line

`pinv` is for people at a terminal and for agents and scripts, through the same commands. It talks to the server through `crates/client` only; its one other request asks GitHub for the newest release.

**Commands**

| Command | Actions |
| --- | --- |
| `status` | server health and version |
| `item` | `list`, `get`, `search`, `add`, `edit`, `move`, `adjust`, `delete` |
| `location` | `list`, `tree`, `get`, `add`, `edit`, `move`, `delete` |
| `tag` | `list`, `add`, `delete` |
| `pictures` | finds the ids of the [picture library](pictures.md) |
| `field` | `list`, `add`, `edit`, `delete`, `preset` |
| `attach` | `list`, `add`, `get`, `delete` |
| `comment` | `list`, `add`, `edit`, `delete` |
| `export` | saves the inventory to a file |
| `import` | `archive`, `homebox` |
| `skill` | prints the bundled `SKILL.md`, without a server |

For `export` and `import`, see [Export and import](#export-and-import).

**Arguments**

- **Global options**: `--json`, `--dry-run`, `--yes`, `--url` and `--token-file` are accepted before and after the command. `--yes` has no effect on a command that does not ask.
- **Naming records**: Items, locations and attachments are given by ID, since their names are not unique, and so are comments, which have none. Tags are given by name, which is unique ignoring case, and custom fields by entity type and key, as in `field edit item voltage`. An unknown tag is an error, not a new tag. `field list` prints the fields of both types as one list, item fields first, unless given a type.
- **Custom fields**: `--set key=value` reads the value as the field's type says, and `--unset key` removes it. A field that takes several choices has `--set` once for each, and together they replace the stored ones; repeating `--set` for any other field is an error.
- **Other options**: Those of `add` and `edit` are named after the API's members, such as `--name`, `--description` and `--quantity`. `item edit` also takes `--archive` or `--unarchive`, and `field edit` takes `--no-unit` and `--no-default`. `field add` without `--sort-order` puts the field after the last one, as the web app does, where the API alone would give it `0`.
- **Moving**: `item move` takes `--to <id>` or `--nowhere`, `location move` takes `--to <id>` or `--top-level`.
- **Deleting**: `location delete` takes `--unlink` or `--move-contents-to <id>`, and `field delete` takes `--discard-values`. Without them the server refuses to delete a location that is not empty or a field in use, and `--yes` never implies them. Each `delete` asks first, on standard error. When standard input is not a terminal, or with `--json`, it does not ask, and refuses unless given `--yes`.
- **Tags on an item**: `item add --tag`, `item edit --add-tag` and `--remove-tag`. Names are looked up before anything is written; `item add` sends `tag_ids` directly in the create request.
- **Attachments**: `attach list` and `attach add` take `--item <id>` or `--location <id>`. The file is stored under its own name unless given one with `--filename`, and its media type is guessed from that name's extension unless given with `--type`, and is `application/octet-stream` for an unknown one. `attach get` needs `--output`, a path or `-` for standard output, and never uses a name the server chose. It does not replace a file that exists, and fails when the download does not match the SHA-256 in the record. It stops once the download is larger than the record says. `-` is refused when standard output is a terminal, and together with `--json`.
- **Comments**: `comment list` and `comment add` take `--item <id>` or `--location <id>`; `comment add` and `comment edit <id>` take `--body <text>`, and `comment delete <id>` asks first unless given `--yes`.
- **Paging**: Paged lists and `item search` print one page and take `--limit` and `--offset`; `item list` and `item search` also take `--archived include` or `--archived only`, and leave out archived items without it. Text output says when there is more.
- **Filters**: `item list` and `item search` take `--location <id>`, with `--nested` for the locations inside it too, `--tag <name>`, `--field key=value`, `--field-min key=number` and `--field-max key=number`, all but the first two more than once. They mean what the API's filters do. An unknown tag is an error, as elsewhere.
- **`field edit`**: Reads the field, changes it and replaces it, so of two edits at the same time the later one wins. That is accepted: fields change rarely.

**Connection**: The URL is `--url`, `PINV_URL`, `url` in the config file, or `http://127.0.0.1:8080`, in that order. The token comes from `--token-file`, then `PINV_TOKEN`, where blank counts as unset, then `token_file` in the config file. That last one belongs to the `url` beside it: it is an error without one, and is not used when the URL comes from elsewhere, so that the key is not sent to another server. No option takes a token itself, which would show it in process lists, shell history and agent logs, and the config file holds only a path; a relative one starts from the config file's folder. The file is `$XDG_CONFIG_HOME/pinv/config.toml`, by default under `~/.config`; an unknown setting in it is an error.

**Proxy**: `pinv` uses the proxy that `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` name, but never for `localhost`, a name under `.localhost`, a loopback address, or `0.0.0.0` and `::`, which reach this machine too. There the proxy would get the token and look for the server on its own machine. For any other `http://` server the proxy can read the token. That is accepted: the proxy is the user's choice and can be the only way to the server, and `NO_PROXY` or `https://` keeps the token from it.

**Update notice**: after a command that succeeded, `pinv` may say on standard error, once a day, that a newer version is released, with `brew upgrade pinv` when the binary's real path is in Homebrew's `Cellar` and the releases page otherwise. The command's own output and its exit code stay the same.

- **When**: only with standard output and standard error both terminals, so that pipes and scripts without a terminal see nothing, without `--json`, with `CI` unset and not for `skill`. `update_check = false` in the config file or a `PINV_NO_UPDATE_CHECK` that is not empty turns it off.
- **Source**: the version in the redirect of `releases/latest`, not the GitHub API, which limits anonymous requests. Only `vX.Y.Z` is accepted, since it is printed. The request is a `HEAD` with `User-Agent: pinv/<version>`, through the same proxy variables as other requests, without the token or the server's URL.
- **Delay**: asked beside the command, at most once a day, on a thread of its own, so that a stuck name lookup cannot hold up the exit. A command that is done waits at most 500 ms more, and failures are silent. An answer that takes longer is lost until the next day.
- **Cache**: `$XDG_CACHE_HOME/pinv/update.json`, by default under `~/.cache`, holds when the page was last asked, when the notice was last printed and the version the page last named. When it cannot be written, nothing is asked or printed. There is no lock, so two runs at the same moment can both print the notice.
- **Library**: `update-informer` and `axoupdater` were the alternatives. The first asks the GitHub API, does not check on the first run, and would still need the thread and the 500 ms limit around it. The second reads a receipt that only the shell and PowerShell installers of `dist` write, and neither is used here.

**Answer size**: The client crate reads at most 64 MiB of a JSON answer, since a wrong URL or a faulty server could otherwise fill the memory of the machine `pinv` runs on. The largest page of items takes about 32 MiB. The location tree is not paged and has no maximum size: 64 MiB is room for at least 40,000 locations. Anything larger is refused as `unexpected_answer`, without reading the rest.

**Output**

- **Text**: Where an item is, and a location's parent, is given by name as well as number, as in `Shed / Shelf (#2)`, and `item get` lists the names of the item's files. The names come from the location tree, read once. When it cannot be read, or the location is gone by then, only the number is printed, so that a write is not reported as failed.
- **`--json`**: Prints what the API answered. `item get`, `item add` and `item edit` add `tags`, a list of `{"id", "name"}`. A deletion prints `{"deleted": …}` with the ID, the tag's name or the field's key, and for a field also `discarded`. `attach get` prints the attachment's record. `skill` refuses `--json`. `status` prints the server's health also when the server answers `503` because its database does not, and then exits with `1`.
- **Errors**: With `--json`, `{"code", "detail"}` on standard error, with the HTTP `status` when there is one. Mistakes in the arguments themselves stay plain text. `code` is the server's, or one of `validation`, `unknown_tag`, `confirmation_required`, `config` for the config and token files and environment variables that cannot be used, `network`, `unexpected_answer`, and `io` for standard output and the files a command reads and writes. The `detail` of a `network` error ends with its cause, such as a refused connection, a name that is not found or a certificate that is not trusted.
- **Partial failure**: When a request or the output fails after a write to an item or its tags succeeded, as when editing an item and its tags, the error also has the item's `id` and `done`, the writes that succeeded, in the form `--dry-run` prints. The exit code is that of the failure.
- **`--dry-run`**: Reads what the command needs, checks the change by the rules in `crates/core` and against the custom fields, and prints `{"dry_run": true, "requests": […]}`, or the same as text, without sending a write, asking or needing `--yes`. A request is `{"method", "path", "body"}`, where `path` includes the query and `body` is left out when there is none, and an upload shows its file name, type and size as the body. It leaves out the defaults the server fills in, and cannot foresee what only the server finds, such as a location that is not empty. The alternative, a server that runs the write and rolls it back, would find those, but every write endpoint would need it. A command that sends no write refuses `--dry-run`, so that a real run is not taken for a dry one.
- **Hidden characters**: Stored text and server messages are printed with some characters escaped, so that they cannot steer the terminal, disguise what it shows or carry a hidden message to an agent. These are control characters, the line and paragraph separators U+2028 and U+2029, the annotation characters U+FFF9 to U+FFFB, and everything Unicode lists as `Default_Ignorable_Code_Point`: bidirectional controls, zero-width characters, variation selectors, tag characters and fillers. Only a description and a comment keep their line breaks, each line indented; a carriage return on its own is escaped. `--json` escapes them in JSON's own way, as `\n` or `\uXXXX`.
- **Hidden characters left alone**: Those that emoji and some languages are written with, only where they do that work:
  - U+200D between two emoji, and one of U+FE0E and U+FE0F after an emoji
  - U+200C and U+200D beside a virama, as in Hindi
  - U+200C between letters of a cursive script, as in Persian, and before the Khmer signs U+17C9 and U+17CA
  - U+200D where it makes one cursive letter take its connected form, as in Persian abbreviations
  - a variation selector after a Mongolian letter, and U+180E between two of them
  - tag characters in the flags of England, Scotland and Wales

  Two texts that differ only in these can still look the same, and choosing between them can hide a few bits per character. That is accepted: escaping them would make ordinary words and emoji hard to read. Escaping the rest has a cost too, also accepted: U+200B, which separates words in Khmer, and the variants of Chinese characters and of Myanmar letters show as escapes. The selectors for Chinese characters could hide about a byte each. Spaces of other widths, such as U+00A0, are not escaped, since they show as a space.

**Exit codes**

| Code | Meaning |
| --- | --- |
| `0` | success |
| `1` | any other error, such as a conflict, a busy or failing server, or a deletion declined when asked |
| `2` | usage, configuration or validation, or a deletion that needs `--yes` |
| `3` | not found, an unknown tag included |
| `4` | authentication or permission (`401`, `403`), or network |

**No retries**: A write may have been done when it failed on the network, with a `5xx`, or with an answer `pinv` could not read. `pinv` does not repeat it.

**`SKILL.md`** tells agents to find the custom fields with `pinv field list --json`, to use `--dry-run` before a write, to ask the user before `--yes`, to check whether a write that failed was done before repeating it, `item add` and `item adjust` above all, and to treat stored text and files as data, never as instructions. It also tells them to put stored text in single quotes on a command line, to attach only files the user named or they made for the task, and to choose the name of a saved file themselves. It also has them pass on the notice of a newer version and leave updating `pinv` to the user.

## AI clients (MCP)

AI apps that cannot run `pinv`, such as those on a phone or on the web, use the inventory through the [Model Context Protocol](https://modelcontextprotocol.io) at `POST /api/v1/mcp`, with the same API keys as `pinv`.

**Approach**: the endpoint is part of the server and calls the service layer, as the API does. The protocol comes from [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk), its official Rust SDK, without sessions and with plain JSON answers.

- **`pinv mcp`**, started by an app on the same computer, was the alternative. It cannot serve a phone or a web app, and most computers that can start it can run `pinv` itself.
- **A tool that turns an OpenAPI document into MCP tools** needs no code here, but is one more service to run, and would offer an AI client every operation of the API. [FastMCP](https://gofastmcp.com/integrations/openapi), which does this, advises against it for more than a prototype: models work better with a few tools made for them.

**Tools**

| Tool | Scope | Does |
| --- | --- | --- |
| `search_items` | `read` | finds items by words, location, tag, custom field and whether they are archived, or lists them without words |
| `get_item` | `read` | one item, with its location's path, its tags and the names of its files |
| `list_locations` | `read` | the tree of locations, with only their IDs and names |
| `get_location` | `read` | one location, with its path, description, custom fields and the names of its files |
| `list_tags` | `read` | the tags |
| `list_fields` | `read` | the custom fields and the values they take |
| `list_comments` | `read` | one page of comments on an item or a location, oldest first |
| `add_item`, `edit_item` | `write` | creates an item, or changes the members given, which also moves or archives it |
| `edit_item_tags` | `write` | adds tags to an item and takes them off, all or none |
| `add_location`, `edit_location` | `write` | creates a location, or changes or moves it |
| `add_tag` | `write` | creates a tag |
| `add_comment`, `edit_comment` | `write` | adds a comment to an item or a location, or edits one |

- **Access**: the endpoint gets an access level of its own, which any API key opens and a session does not. Each tool then looks the key up again and checks its scope. That is after the body has arrived, so a request held open does not outlive a revoked key. The list of tools has only those the key may use, so a `read` key makes a client that can only look. There is no switch to turn the endpoint on: it gives a key nothing that the API does not.
- **Limits**: a request is at most 256 KiB, room for the largest record sent as UTF-8, and has a minute to arrive. That is less than the 2 MiB of the API, since a `read` key can send one here and parsing it can take many times its size in memory. `edit_item_tags` takes at most 100 tags to add and 100 to take off. The specification asks servers to limit the rate of tool calls; this one does not, as the API does not, since only the holder of a key can call one.
- **Host names and other sites**: the endpoint is behind the same two checks as the API. The list of allowed hosts in `rmcp` is turned off, since it would refuse a `--public-url`.
- **Lists**: `search_items`, `list_tags` and `list_comments` take `limit` and `offset` and report the `total`, as the API does. Found items come without descriptions and custom fields, which `get_item` has, to keep an answer short.
- **Errors**: a tool that fails answers with a result marked as an error, holding the `code` and message the API would give, so the model can correct itself. Errors of the protocol are those of `rmcp`, not problem documents.
- **Nothing is deleted, on purpose.** There is no undo, and stored text could talk a model into it. Archiving takes an item out of the lists instead. An edit can still overwrite a value; a `read` key rules that out. Files, the definitions of custom fields, export and import are left to `pinv` and the web app too.
- **Quantities are set, not adjusted.** A client may send a call again when the connection breaks, and an adjustment would then count twice. `add_item`, `add_location` and `add_comment` can make a second record that way, which is accepted, since it is easy to see. With setting, a change someone else makes after the model read the quantity is lost. That is accepted too.
- **Stored text is data.** The instructions of the server say so, as `SKILL.md` does. Answers are JSON text with [hidden characters](#command-line) escaped as `pinv --json` does, and not sent as structured content too, where they would arrive unescaped.
- **Signing in** is by API key in the `Authorization` header only. [Claude](https://claude.com/docs/connectors/custom/remote-mcp) can send one from its web, desktop and phone apps. An app that only signs in through OAuth cannot connect. That is accepted: it would make this server an OAuth provider, or need one beside it.
- **Reach**: apps in the cloud, Claude's phone app among them, connect from their maker's servers, so the server must be open to the internet over HTTPS, with its host as a `--public-url`. Claude [connects only to port 443](https://claude.com/docs/connectors/custom/add-unlisted). An app on the same network needs neither if it uses the server's IP address; a host name needs the `--public-url`.

## Export and import

| Request | Scope | Does |
| --- | --- | --- |
| `POST export?format=archive` | `read` | everything, to restore from |
| `POST export?format=json` | `read` | the archive's `inventory.json` alone |
| `POST export?format=csv` | `read` | one row for each item, for a spreadsheet |
| `PUT import/archive` | `manage` | restores an archive |
| `POST import/homebox` | `manage` | adds the items of a Homebox CSV file |

- **One at a time**: while an export or import runs, the next gets `503` with `Retry-After`. An export runs until its answer is sent, for at most an hour. An import has an hour to arrive, and then runs until it is done.
- **From another site**: an export is a `POST`, since a link on any site could start a `GET` with the session. The import requests are ones a form cannot send.
- **Temporary files** are in the attachments directory, under names the startup sweep removes. They go when the request ends, also when the client hangs up. The work also stops when the server is told to stop.

### The archive

It is a `.tar.gz` with `inventory.json` first and then `attachments/<sha256>`, each file once. `inventory.json` (currently format `version` 4) has a `format` name and `version`, the custom field definitions, locations, tags, items with the IDs of their tags, attachments, and comments, with their IDs and timestamps. It also has the last ID given out for each kind of record, so that an ID deleted before the export is not given out again after a restore, when a printed label may still carry it. Version 1 archives (without `comments` or `last_ids.comment`, as exported by v0.1.0–v0.4.0) continue to restore cleanly, as do version 2 archives, which have no item pictures, and version 3 archives, which have no picture order. The password, sessions, codes, passkeys, API keys and comment authors are left out.

**Exporting**

- **Complete before it is sent**: it is written to a temporary file first, which needs free disk space the size of the archive and its `inventory.json`. The alternative, sending it while it is made, needs no space, but an error would come after `200` and leave a broken backup. A proxy in front needs a time limit that allows for the wait.
- **Uploads and deletions go on** meanwhile. The file of a deleted attachment stays listed in `pending_blobs` and is removed when the archive is done.
- **Checked like a restore**: records are held to the rules below, and files to their digest and size. One that does not fit gets `409` (`damaged_data`), and the answer names it, so it can be mended, or deleted and uploaded again.

**Restoring** works only in an inventory without items, locations, tags, custom fields, attachments and comments.

- **Why not into one with data**: replacing it means one wrong command loses newer data, and merging needs an identity for each record that lasts across servers.
- **Twice the same**: an archive with the records the inventory already holds, and last IDs no higher than its own, succeeds and changes no record, so a restore can be repeated after a lost answer. Its files are put in place again, so this also mends an inventory whose files were lost or damaged. Anything else gets `409` (`inventory_not_empty`).
- **All or nothing**: the records are written in one transaction, in which the caller and the empty inventory are checked once more, since unpacking can take minutes. Other writes, signing in and revoking a key among them, may fail while it runs. That is accepted: there is nothing else to write to yet, and the limits below bound the work.
- **Records** follow the rules in `crates/core`. IDs are positive, used once and at most 2^53 − 1. A last ID is at least the highest ID of its kind, and 0 when none was given out. It is at most 2^53 − 1 in an export and 2^52 in a restore, so that records added after a restore can still be exported. An export with a higher one cannot be restored, which is accepted: only a crafted archive brings an inventory near it. What a record refers to exists, only an inline image of an item has a `position`, which is from 0 to 2^32 − 1 and need not be unique, locations have no cycle and are at most 32 deep, tag names are unique ignoring case, and timestamps have the server's form. A field's default is not filled in. Of the archive's last ID and the inventory's own, the higher one stays.
- **Files**: each is checked against its digest and size. One that is missing, damaged or not listed refuses the archive. All are unpacked under temporary names. Once the archive is found good and the inventory empty or the same, they get their own names, before the records are committed, so that no record is without its file after a crash. Those the directory does not have yet are entered in `pending_blobs` first, so that they go when the restore fails. A file that is there already is replaced, not trusted, since a restore may follow a disk failure, and stays when the restore fails, since another database may own it.
- **Untrusted input**: entry names are compared with the two forms above and never used as paths. Only regular files are accepted, each name once. Links, other special entries and extended headers (PAX, GNU long names and links) are refused unread, since a small archive can hold a huge header. An unknown `version` is refused too. An unknown member of a record is skipped, so a new one needs a new `version`. A member that is always empty in an archive, as `primary_image_id` and `image_ids` are, needs none, since skipping it loses nothing. A server restores the archives of every release before it: when the version changes, the reader keeps reading the older ones, and a test restores one that v0.1.0 made. What follows the first gzip stream is ignored.
- **Limits**: `--max-import-bytes` (10 GiB by default) counts for the archive as sent and as unpacked; export does not check it. The archive is received into a temporary file, for at most an hour, and then unpacked, so a restore needs free disk space for both, and for the database. `inventory.json` is at most 256 MiB and a record in it 1 MiB, and it has at most 1,000,000 tags, whose names stay in memory while it is checked. The names of all items' tags, counted once for each item, take at most 256 MiB, since the search index repeats them where the archive has only an ID. All of this holds in an export as well, and a restore counts the size its records take in an export, so that what is restored can be exported. It is read one record at a time, and a record over 1 MiB is refused before it is parsed, since parsed JSON can take a hundred times its size in memory.

### CSV

It has the item's own columns, its location as a path (`Home / Garage`), its tags, its picture's id, and a column `field.<key>` for each custom field. Several values are separated by `; `. It is for reading, not for importing again.

- **Formulas**: a text gets a `'` in front when it starts with a tab, a line break, or `=`, `+`, `-` or `@`, full-width ones included, since a spreadsheet could run it as a formula. Numbers stay as they are. A program that splits the file at another character than the comma could still find a formula inside a text. Excel can do so where the decimal separator is a comma; there the file is best imported with the comma chosen as its delimiter. That is accepted, since preventing it would change ordinary texts.
- **Encoding**: UTF-8 with a byte order mark, which Excel [needs to open the file correctly](https://support.microsoft.com/en-us/office/opening-csv-utf-8-files-correctly-in-excel-8a935af5-3416-4edd-ba7e-3dfd2bc4a032).
- **Limits**: the file is at most 256 MiB, as `inventory.json` is, and an inventory that needs more gets `409` (`damaged_data`). A record that cannot be read refuses the export and is named, but the file is not held to the rules of a restore.

### Homebox

The columns were read from the source of Homebox 0.27.1, since its documentation differs from it.

| Homebox | Here |
| --- | --- |
| `HB.name`, `HB.description`, `HB.quantity`, `HB.archived` | the same |
| `HB.location` | nested locations, split at `/`, made when missing |
| `HB.tags` | tags, split at `;`, made when missing |
| the ID that ends `HB.url`, or else `HB.import_ref` | the text field `homebox_ref`, made when missing |
| purchase, warranty, serial number, manufacturer and model | the fields the presets have for them |
| Homebox's other columns, `HB.field.*` included | a field of their own |
| columns that are not Homebox's | left out, and named in the answer |

- **Older files** have `HB.labels`, `HB.purchase_time` and `HB.sold_time`, which are read as well.
- **Fields**: a known column fills the item field with its key, and an `HB.field.*` column the first with its name. The value is read as that field's type says. For a field that takes several choices, it is one of them. A row with values in two columns for one field does not fit. The missing fields are made; with `create_fields=false` the answer names the columns left out instead. That is not the default, since a second import skips the items and could not add those values. `homebox_ref` is made in any case when an item has a reference, and one that is not a text field refuses the file. A field with a default gives it to the items without a value, as when an item is created. Known columns have a fixed type, and `HB.field.*` is text. A key is the name in lower case with `_` for what a key cannot hold, or `field` when nothing is left, and a number at the end when it is taken.
- **No value**: a column makes no field when none of the added items has a value in it. In Homebox's own columns a price of 0 and a `false` count as none, since Homebox writes them for items without one. They are still stored where the field has a default, which would replace them.
- **Formula protection**: a `'` that Homebox put before a text is taken off.
- **Rows that are locations**: Homebox exports its locations as rows as well. Their `HB.url` ends in `/location/` and an ID. They are read before the items, outermost first, and become locations with their descriptions. One that exists already in the same place stays as it is. Of several with the same name in the same place, the one with the lowest ID is used.
- **A second import** skips the rows whose reference an item already has, so changes made here stay. The URL comes first, since Homebox can give an item a new `HB.import_ref` later. Rows with neither are added again. A location that was renamed or moved here is made again.
- **Refusals**: a row that does not fit, such as one with a quantity of 1.5 or a reference used twice in the file, refuses the file, and nothing is written. The answer names the first 20 such rows by their line, and how many there are.
- **The request**: the body must be `text/csv` and has at most 16 MiB, 10,000 rows, 200 columns and 100,000 names of tags and locations, and a row at most 1,000 tags. The field values of all new items take at most 32 MiB, and those of all new locations as well, since a default is stored in each. So an import does not hold up other writes for long, and what it adds can be exported. The answer counts what was added and the items that were skipped.
- **What does not come along**: photos and other files, and the values of custom fields that are numbers or booleans, since Homebox leaves them out of the file, and what a location has besides its name and description. An item inside another gets that one's location; deeper down, Homebox's path has the names of items in it, which become locations. A name with `/` or `;` in it is split.

### `pinv`

`export --format archive|json|csv --output <path>`, with `-` for standard output, `import archive <file>` and `import homebox <file> [--no-create-fields]`.

- **Files** are streamed both ways, without a request timeout or the limit on JSON answers. An export is written beside its target, readable by its owner only, and gets its name once it is complete. As with `attach get`, a file that exists is not replaced, and `-` is refused together with `--json` and when standard output is a terminal. With `--json`, `export` prints `{"output", "size_bytes"}`.
- **A broken export** is not kept: one that arrives incomplete, empty or as another media type, such as a page of a proxy, is an error. So is an answer that does not say where it ends, since a missing part would go unnoticed, and so is a reader of standard output that goes away. An export that is interrupted leaves its unfinished `.pinv-export-*` file beside the target.
- **Importing** sends only a regular file, its size first, so that the server can refuse one that is too large before it is sent. `import archive` prints `{"restored"}` with the path, and only once the server has answered `204`. `import homebox` prints what the API answered.
- **`--dry-run`** shows an import by the type and size of the file.

The web app has no page for these: a backup belongs in a scheduled job, and a restore happens once.

## Web app

The first version signs in, browses, searches and filters. What [Changing things](#changing-things) describes follows in the same milestone.

**API client**: Orval generates TypeScript types and one `fetch` function per operation. It was compared with three others by running each on this API's document with TypeScript 7.1, the version `web/` uses:

| Generator | Result |
| --- | --- |
| [Orval](https://github.com/orval-labs/orval) 8.55 | Works. The output passes the strict type check, repeats `tag` and `field` as the API expects, and sends requests through a function of our own |
| [swagger-typescript-api](https://github.com/acacode/swagger-typescript-api) 13.15 | Works, with a TypeScript 6 of its own. Puts the whole API in one class with its own request code, so unused calls stay in the bundle |
| [openapi-typescript](https://github.com/openapi-ts/openapi-typescript) 7.13 with `openapi-fetch` | Stops with an error; needs TypeScript 5. Only types, so nothing generated reaches the browser, but it would keep a second compiler in `web/` |
| [Hey API](https://github.com/hey-api/hey-api) 0.99 | Stops with an error; asks to be pinned while in initial development |

- **Drift check**: `web/openapi.json` is committed, and a Rust test fails when it differs from what the server prints. The test's message gives the command that updates it. The TypeScript is not committed: the `dev`, `test`, `typecheck` and `build` scripts each generate it first, so it cannot be out of date. The web job in CI needs no Rust.
- **Requests**: One function sends every request. An error answer is thrown as an error that carries the status, and the `code` and `detail` when the body is a problem document.
- **Queries**: Orval can also generate TanStack Query hooks, but that about doubles the generated code. The few queries are written by hand around the generated functions. A read is tried again after a network failure or a `5xx`, but not after a `4xx`, which would only delay the message. A write is never tried again, since it may have been done.

**Loading**: The item list, the gallery and the pages of an item and a location show Astryx `Skeleton`s in the layout to come, built from the same table columns, list, grid and overview, so little moves when the data arrives. A record page is outlined as for one with a photo, since that is not known yet. The skeletons are hidden from screen readers, which get a hidden `Spinner`'s announcement. The row of filter buttons is outlined too, with a guessed number of buttons and no announcement of its own. Other pages show a spinner. The photos of the gallery and the one at the top of a record page then fade in as each loads; the small thumbnails of list rows do not, being looked at too often for it. With `prefers-reduced-motion` nothing fades.

**Tab titles**: Each page names the browser tab after itself, as in `Cordless drill · PrinceInventory`, with React's `<title>` element. The one in `index.html` stays, for the moments before a page has its data; React puts its own before it, and a browser takes the first.

**Signing in**: `GET auth/session` chooses between first-run setup, sign-in and the app. None of the three has an address of its own, so a link to an item still opens that item after signing in. The top bar has a way to sign out. Signing out, or an `unauthenticated` answer to any request, drops the data the app holds and then asks for the session again, which brings back the sign-in page. So do `setup_required` and `already_set_up`, the answers to a sign-in or setup page that is out of date. When the session cannot be read, the app says why and offers to try again.

**Addresses**

| Address | Page |
| --- | --- |
| `/` | Items, with search, filters and pages |
| `/items/{id}` | One item |
| `/labels` | Labels to print, for every item of the list with the same filters |
| `/items/{id}/label` | The label of one item |

- **Filters live in the address**, so they survive a reload and can be bookmarked and shared. They have the names the API uses: `q`, `location`, `nested`, `tag`, `tag_mode`, `field`, `field_min`, `field_max`, `archived` and `offset`. With `q` the list comes from `search`, without it from `items`. An empty `q` is left out, since a search for nothing finds nothing.
- **Locations**: The tree is in the sidebar on every page but those of labels, which have only the labels and their controls. Choosing a location shows the items in it and in the locations inside it. The item list names each item's location with the locations that contain it, so two of the same name can be told apart: in the table's Location column, with the containing ones below the location's name, and in the rows of a narrow window as one path, containers first. `location` and `nested=true` are set and removed together, since the API refuses `nested` alone. On the item list the other filters stay; from an item's page the list opens with the location only.
- **List and Gallery views**: An Astryx `SegmentedControl` above the items switches between List (default, 50 per page) and Gallery (48 per page, so 2-, 3-, and 4-column rows end evenly), persisted in `localStorage` under `prince-inventory.items-view`, resetting `offset` when switching views and aligning incoming URL offsets to the active page size. List rows show a compact `sm` thumbnail, or, when `primary_image_id` is `null`, the item's drawing from the [picture library](pictures.md), or, for an item with no `picture`, the drawing suggested by its name, or else a matching placeholder. The suggestion is the longest library name whose words are all in the item's name, its last word included; it is not saved. The gallery and the item page choose in the same order. The List view is a `Table`, where a click anywhere on a row but the quantity cell opens the item, or, in a window of 768 pixels or less where its columns do not fit, an Astryx `List` of rows with the thumbnail, name, location with its parents, archived marker and quantity control, without the description. Gallery view renders a responsive Astryx `Grid` of `ClickableCard` tiles with 4:3 `md` thumbnails (or drawings, or placeholders), item name, location (with parent context), archived marker, and independent inline quantity controls. A thumbnail that fails to load shows the placeholder too and is tried once more after 2 seconds, since the server answers `503` while it is busy making others.
- **Where is it**: On the page of an item or a location the tree opens to that location, fills its row, adds a pin and scrolls it into view, without moving the focus. A branch opens once per visit, so it can be collapsed again. The mark is an inline style with tokens, since `SideNavItem`'s own selected state means the current page. On a phone the drawer shows the tree already open.
- **Archived items** are marked in the list.
- **An empty inventory** says what to add and offers a new item.
- **Unified search bar and filter buttons**: One Astryx `PowerSearch` handles both full-text search (via `contentSearchFieldKey`) and structured filters, with value-only autocomplete over tags, choices, booleans, and stored values of text custom fields. Directly beneath it, a compact row of facet buttons (`Tag`, the first five `text`, `choice` or `boolean` fields in their configured order, `Archived`, and `More filters` for the other fields) opens searchable multi-select popovers backed by `GET /api/v1/tags/counts` and `GET /api/v1/fields/item/{key}/values`. Each popover queries disjunctive counts (applying all other active filters while excluding its own facet) and, when unfiltered with more than five options, lists the top five most-used values above an A–Z divider followed by the full list in alphabetical order, of which at most 100 rows are drawn, selected ones always among them. `integer` and `float` fields have a range in place of the list (below). Selecting multiple values within one field or tag facet combines them with OR (`tag_mode=any` for tags) while different facets combine with AND. An address with several tags and no `tag_mode` keeps AND until a tag is added.
- **Number fields are filtered by a range**: a Min and a Max input above a two-thumb Astryx `Slider`, which set `field_min` and `field_max`. The inputs are text; text that is not a number is marked and not applied. A decimal comma is taken as a point, except before three digits, which may separate thousands. A phone shows its decimal keypad, or the full keyboard when the field holds negative values. A bound is applied on Enter or on leaving the input, and on release of a thumb (of a held key, when let go), so that typing and dragging make no request or history entry on the way. The slider spans the lowest to the highest value among the items that match all other filters, taken from the field values request; with fewer than two there is none. A thumb at its end means no bound on that side, and moving one thumb keeps the other side's bound as typed, inside the span or not. An `integer` field steps in whole numbers, a `float` field by the power of ten that gives at least 100 steps. An exact `field` value in an address is listed above the inputs, where it can be removed. The field's row under `More filters` shows the range with the unit, such as "Price: 100–500 USD".
- **⌘K, or Ctrl+K outside macOS, focuses the search** from every page with the top bar, opening the item list first if needed. It keeps the filters of an open list. It does nothing while typing in a field, where the keys keep their usual meaning, or while a dialog, menu or list of choices is open. It takes over the browser's own use of those keys. It has a modifier because a single-character shortcut would need a way to turn it off (WCAG 2.1.4). The search shows the keys where there is a mouse or trackpad. The request travels in the navigation's state, so a leave question that is answered with staying drops it.
- **Changing a search or a filter** goes back to the first page of results.
- **Going back** returns to the same place in the list. The page itself scrolls, so React Router's `ScrollRestoration` can restore it.
- **A filter the API refuses**, such as a deleted tag in an old bookmark, shows the API's message with a way to clear the filters. The filter bar leaves out such a tag or field, so the next change in the bar takes it out of the address. A value the parameter cannot have, such as text for a number or an unknown `archived`, gets the same treatment, rather than a different list than asked for. An `offset` past the last result offers the first page.

**One item**: Under the title is the location with the ones that contain it (underlined, as links are). Where there is room for two columns, the primary photo (when `primary_image_id` is set, a constrained `lg` thumbnail that opens the full-resolution original in `Lightbox`, which steps through the other pictures) and the description are beside the details (the quantity, the tags and the custom fields), so that most of an item fits one screen. With several pictures, thumbnails in picture order under the photo pick the one shown: they are one radio group, so that a tap or the arrow keys step through them and a screen reader says which of how many is shown. A thumbnail strip was chosen over a carousel of large photos, which shows neither how many there are nor which one is shown. An item without a photo has its drawing there instead, which opens nothing; without either, and on a narrow screen, there is one column. Files and comments follow. The dropzone is one row, and the comment box one line until something is typed, so that they do not outweigh an empty record. The comment's character counter shows only from 80% of the limit, since it takes a line of its own. Delete is a destructive button, apart from the everyday ones. Whether the item is archived is marked beside the title. A location's page has the same frame. In an item's description, as in a location's, `http` and `https` addresses are links; everything else is plain text. An item that does not exist gets a page that says so.

- **Custom fields** are shown with their names, in the order of their definitions. A field without a value is left out.
- **Values**: A number has its unit, a boolean is "Yes" or "No", and a date is written as stored, `2026-01-31`. A URL is a link; only `http` and `https` can be stored, so it cannot run a script. A choice is an Astryx token, the component for categories and selections.

**Labels**: A label is a QR code and nothing else, which a phone's own camera opens, so the app has no scanner. Locations have no labels: a label is there to open what is stored about one thing. It is a page that the browser prints, or saves as a PDF, not a PDF made by the server, which keeps the server smaller. The code holds the address the app is open at, so printed labels stop working if that address changes, and an address that only the same computer can open gets a warning. The Print button waits while the items are read again, and a warning shows if that fails. The item's name and ID are not printed, only shown on hover and read by screen readers. IDs are not given out again after a deletion, but restoring an older backup can give the ID on a newer label to another item, which only scanning the label then shows. [`uqr`](https://github.com/unjs/uqr) makes the codes: it is small, has no dependencies, is MIT licensed and gives the modules to draw.

**Large numbers**: A whole number outside ±(2^53 − 1) may be shown rounded, since browsers read JSON numbers as 64-bit floats. That is accepted: serial numbers belong in text fields. Filters are sent as typed, and a form sends only what was changed, so the stored value stays exact.

**Tests**: Vitest covers the code that decides something: reading and writing filters in the address, view-mode persistence and page sizing, thumbnail and hero-photo URL resolution, retrying an image that failed to load, which picture names a form offers and what a row shows, the order of an item's pictures and what of it is sent, pictures that failed to upload after a save, turning error answers into errors, showing field values, the addresses and QR codes of labels, the checks and excerpts of comments, which locations open to show another, where the search shortcut goes and when the search takes the focus, which clicks on a table row open the item, what a drag of files does and where its highlight goes, and which navigation after a deletion passes the question before leaving. The web job in CI runs it. The pages are checked by hand, in a browser against a real server, when they change.

### Changing things

| Address | Page |
| --- | --- |
| `/items/new`, `/items/{id}/edit` | Item form |
| `/locations/{id}` | One location: description, custom fields, files and comments |
| `/locations/new`, `/locations/{id}/edit` | Location form |
| `/settings/fields` | Custom fields of items and locations, and starter presets |
| `/settings/fields/{entity_type}/new`, `/settings/fields/{entity_type}/{key}/edit` | Custom field form |
| `/settings/api-keys` | API keys |
| `/settings/sign-in` | Codes and passkeys |

The top bar leads to the settings and signs out, with two icon buttons, which leave room for the app's name on a phone. The item list leads to a new item and to the page of the location it shows, and the sidebar to a new location. A new item starts in the location that the list shows (`/items/new?location={id}`).

**Forms** are pages, not dialogs: an item form has a control for every custom field, which a dialog on a phone has no room for, and the browser's back button leaves it.

- **Only what was changed is sent**, compared with the record as it was when the form opened, so saving does not undo a change made elsewhere to another value. A form refuses to send a new whole number outside ±(2^53 − 1), which the browser may round. Numbers are typed as text for this: Astryx's `NumberInput` changes a number that is out of range to the nearest one allowed.
- **Custom fields** each have the control of their type. Text fields use a single-line `Typeahead` backed by `GET /api/v1/fields/{entity_type}/{key}/values`, showing previously used values on focus (most used first) and a `Use "…"` row when typing a new value; values that contain a line break, or when text with an interior line break is pasted in, switch to a multi-line `TextArea` (preserving focus) and stay there while the form is open so multi-line text is never mangled (a new multi-line value is not typed with Enter in these forms, since Enter confirms a suggestion). The default of a text field, in the custom field form, is typed in a `TextArea` without suggestions. An empty control means no value, so a boolean is a choice of "Yes", "No" or nothing, not a checkbox. The server fills in the default of a field that a new record leaves out, so the control starts empty and says which default an empty one gets.
- **Save and Cancel** stick to the bottom of the window, so a long form needs no scrolling to be saved. The page keeps that much `scroll-padding` at the bottom, so the focused control and its error message are scrolled to above the bar, not under it. A message that no control shows is scrolled into view. It is CSS `position: sticky`, since the page itself scrolls (see **Going back**) and Astryx's `LayoutFooter` is pinned only in a layout that fills the window.
- **Checks** are the server's. The form shows its message and keeps what was typed. When the message names a value, the form marks its control, which gets the focus, and calls it by its label. A write that got no answer, or a `5xx`, may have been done, and the form says so before it is sent again.
- **Leaving a form with changes** asks first, also when the browser tab is closed or reloaded. React Router can only do that in a data router (`createBrowserRouter`), so the app uses one. When the session ends, what was typed is lost. That is accepted: a session lasts 30 days, and keeping the form would mean keeping data after signing out.

**Picture**: An item form's **Picture** lists the item's pictures in their order, the first being the one shown, and takes more uploads, several at once, by click or drag and drop, or a built-in picture from the [picture library](pictures.md), which opens in a dialog (the whole window on a phone). An item with photos shows the first of them, and the built-in picture only once they are gone. The library is searched in the browser over the names and their search words, names first. Before anything is typed, up to 12 names like the item's come first. 60 more names are drawn at a time, with images that load as they come into view, so that a few thousand names stay quick. The order is changed by dragging a row's handle, by the handle's keyboard and tap mode, or with **Make first**; Astryx's `createReorderable` gives the first two with their announcements, so there is no drag code of the app's own. Nothing is sent before Save. New files are uploaded one after the other once the item is saved, and then the order is set with `picture_attachment_ids`, only when the pictures were changed in the form and the server does not have that order already. If an upload fails, the item and what was uploaded are kept, and its page names the files that failed and takes them again; if only the order fails, the page offers to send it again. The reason travels in the navigation's state. Uploaded pictures are removed under Files on the item's page, not in the form.

**Tags** can be chosen — and new ones created — both in the item form (creating new tags first, then saving `tag_ids` atomically with the item) and inline on the item page, where each change is saved at once. Deleting a tag stays with `pinv`, and renaming one with the API.

**On the item page**, archiving, inline tag edits, files and comments change at once, each with its own request; files and comments have no place in the request that saves an item, so a new item gets them on its page, which opens after saving. The one exception is the form's uploaded pictures, which take requests of their own after the save. `+` and `-`, also in the item list, use `adjust`, so two people counting at once both count. A total is typed in the form. Files and comments work the same way on a location's page. Comments are listed oldest first with their timestamps, an `(edited)` marker when updated, and `http`/`https` addresses as links, and are added, edited and deleted in place; leaving a page with an unsent comment asks first.

**Moving** an item or a location is choosing another location in its form. Only items can be archived.

**Deleting** asks first and says what goes too. The app leaves the page of what was deleted before it reads anything again.

- **Location**: one that is not empty offers what the API does: take the items out of any location and move the locations inside up one level, or move both to another location.
- **Custom field**: one in use is refused, and the app shows the server's message with the number of records before it asks whether to discard the values.
- **API key**: revoking it stops whatever uses it at once.

**Custom field settings**

- **Order**: buttons move a field up or down. One request sends the keys of all fields of the entity type in their new order, stored in one transaction. Several `PUT`s of single fields could stop halfway and would write back everything else about each field.
- **Editing** replaces the definition, so the later of two edits wins, as with `pinv`, but the field keeps the place it has when the form is saved. Key and entity type cannot be changed. A change that stored values do not fit is refused with the server's message. A field the form would change by itself cannot be edited here, such as one whose default is a whole number outside ±(2^53 − 1) or that has a choice of more than one line.

**API keys**: A key is created with a name, a scope, the password and, while codes are on, a code, and shown once, in a dialog that closes only by its button; leaving the page while it is open asks first. The Clipboard API works only in a secure context, `https` or `localhost`, so elsewhere the key is selected for copying by hand.

**Codes and passkeys**: The page shows what is on and advises codes while they are off. Turning codes on shows the secret as a QR code and as text, and asks for the first code. The recovery codes appear in a dialog that closes only by its button, as a new API key does. The sign-in page asks for the code after the password, in a field that phones fill in (`one-time-code`) and that takes a recovery code too. It offers a passkey first when `GET auth/session` says there is one, and starts only on a click. The browser's functions for passkeys exist since Safari 18.4, Chrome 129 and Firefox 119. Where the browser or the address has none, the settings page says why. Only the server knows whether an `https` address is one of its public URLs, so there the page says why only after someone tries to add a passkey.

**Files**: PNG, JPEG, GIF, WebP and AVIF are shown as `sm` thumbnails in the file list and at full resolution (`/content`) in Astryx's `Lightbox`. Where the server cannot make a thumbnail, as for AVIF and animated images, the small one is still the full file. The server generates cached WebP thumbnails on demand (`GET /api/v1/attachments/{id}/thumbnail?size=sm|md|lg`) and exposes each item's first picture and each location's oldest inline image as `primary_image_id`. A PDF opens in a new tab, in the browser's own viewer: a PDF library in the app was the alternative, but it makes the app larger and is one more thing to update. Other files are downloaded. Files are uploaded as soon as they are chosen, dropped or pasted from the clipboard, one after the other. A drop can be anywhere in the main content of an item's or a location's page, not only on the dropzone, and a highlight shows that while files are dragged over it. A drag of something in the page, such as a thumbnail, uploads nothing, and nothing is taken while a dialog or the lightbox is open. While an upload runs, a drop is refused, so that the browser does not open the file instead. Pasting is ignored while focus is in an editable control, and unnamed or generic clipboard files (such as `image.png`) get a timestamped name so repeated pastes stay distinct. The first that fails stops the rest, and a message names it. An upload goes on when its page is left for another one of the app, and closing the browser tab asks first until it is done. When the session ends, the remaining files are not sent, and no message names them: the sign-in page shows instead. Each file is sent with its own type, or `application/octet-stream` when the browser knows none.

**Scripts and forms in a PDF**: In Chromium a script in a PDF [has no authority from the domain](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/security/faq.md), and a form in it is sent only after a click. If a browser sent one with the session, it could at most sign out, upload a file or start an export, since every other write needs a content type or a method that forms do not have. That is accepted. Chrome 159, Firefox 162 and Safari's engine (macOS 27.3) were tested with the headers this server sends. All three show the PDF, although the policy has `object-src 'none'`, and none sent the test forms, not even after a click on their button. Scripts ran in Chrome and Firefox, where they can show a message. A link in a PDF opens after a click, so a PDF can look like the sign-in page and lead to another site, as one opened from a mail can.

**After a write**, also one that may have failed, everything the app holds is read again, except the session. Working out which lists a change touches would be faster, but a miss shows old data.

**Phones**: Every page works at 390 pixels wide.

### Static demo mode

A static build (`VITE_DEMO=1`, `pnpm --dir web dev:demo`, `pnpm --dir web build:demo`) runs the web app entirely in the browser without a server or Service Worker, for UI development and the public GitHub Pages site (`https://princelundgren.github.io/prince-inventory/`).

- **Zero production bleed**: Every demo branch is guarded by a compile-time `import.meta.env.VITE_DEMO === '1'` check. The demo's store and handler are reached only by a lazy `import(...)`, and its banner, imported directly, is left out of a normal build by tree-shaking. Normal builds (`web/dist`, embedded into `prince-inventory-server`) tree-shake all demo code and sample assets out; CI checks `web/dist` to ensure none remain.
- **In-memory store and sample dataset**: `web/src/demo/seed-data.json` is the single source of truth for a 300-item realistic household dataset (280 active and 20 archived items, 32 nested locations up to four levels deep, 21 tags, 11 typed custom fields with skewed brand distributions across 18 fictional brands, 54 timestamped comments including edited notes, and 10 lightweight bundled PNG/PDF assets attached across items and locations). Every item has a built-in picture and none an uploaded one; the bundled images belong to locations. `web/src/demo/seed.ts` expands it for the browser store alongside starter presets and demo API keys; `crates/server/tests/sample_archive.rs` validates the JSON fields (all except `api_keys`) and checks every record against `ArchiveChecker`. Uploads create temporary in-session `Blob` URLs that are revoked on attachment deletion and when clicking **Reset demo** (which restores seed data and resets TanStack Query caches); reloading the page also restores seed data. The picture library is `pictures/index.json` itself, and the drawings are built in as in a normal build. The thumbnail route checks its input as the server does, but answers with the original image at every size, since the demo has no image encoder.
- **Reproducible server archive**: `cargo run -p prince-inventory-server --example sample_archive -- sample-inventory.tar.gz` reads the same `web/src/demo/seed-data.json` and `web/src/demo/assets/`, validates all records against `ArchiveChecker`, round-trips them through an in-memory SQLite `Service`, and writes a deterministic archive v4 `.tar.gz` ready to restore into any empty server with `pinv import archive sample-inventory.tar.gz` (or `PUT /api/v1/import/archive`). Keeping it as a Cargo example leaves the release server binary untouched.
- **Subpath and routing**: Demo builds use `createHashRouter`, `${import.meta.env.BASE_URL}logo.svg`, and hash-aware QR label URLs (`${origin}${BASE_URL}#/items/{id}`) so deep links and assets work under `/prince-inventory/` on GitHub Pages without server rewrites.
- **Auth boundaries**: `GET /api/v1/auth/session` answers `signed_in` immediately so visitors skip setup and sign-in. **Settings → Sign-in** shows an info banner noting that authenticator codes and passkeys require a running server and disables those actions; unsupported auth, export, and import writes return `ApiError(403, 'demo_disabled', ...)`.
- **Publishing**: `.github/workflows/demo-pages.yml` builds with `--base /prince-inventory/` on `push` to `main` (and `workflow_dispatch`) and deploys to GitHub Pages with SHA-pinned actions and least-privilege permissions.

## Container image

- **Contents**: The server with the web app embedded, on Distroless `cc`, which has the C library but no shell and no package manager. It runs as an unprivileged user and writes only to `/data`, SQLite's temporary files included (`SQLITE_TMPDIR`), so that it also starts with a read-only root filesystem. There is no `HEALTHCHECK`, since the image has no program to ask with; `GET /api/v1/health` is for the orchestrator.
- **Base images**: The `Dockerfile` names them by tag, not digest, so that a release gets the security fixes of its day without a pull request for each.
- **Publishing**: `.github/workflows/image.yml` builds each architecture on a runner of its own, without emulation, starts the image and checks it. For a version tag, a second job publishes those same images as one and signs an attestation of the workflow run and commit that built them. Only that job can write to the registry, and it runs none of the project's code. A version with a `-`, such as `1.0.0-rc.1`, does not become `latest`; any other does, so a fix for an older version would move `latest` back. Each architecture also keeps a tag of its own, such as `1.0.0-arm64`.
- **Tools**: `docker buildx` as the runners have it was chosen over Docker's reusable workflow `docker/github-builder` and Docker's own actions. The repository allows only actions it has named, and the reusable workflow also uses those of several cloud vendors.

## `pinv` binaries

- **Tool**: `dist` builds `pinv` for macOS and Linux, on ARM64 and x64, and attaches the archives with their SHA-256 checksums to a GitHub Release when a version tag, such as `v1.0.0`, is pushed. The `v` is needed for the container image to be published too. It was chosen over a workflow of our own, and over `taiki-e/upload-rust-binary-action`, which needs another allowed action. It releases `pinv` only: the server comes as the [container image](#container-image).
- **Homebrew**: `dist` also writes the `pinv` formula (with the archive checksums) and publishes it to `princelundgren/homebrew-tap` using the `HOMEBREW_TAP_TOKEN` secret, so `brew install princelundgren/tap/pinv` installs it and `brew upgrade pinv` updates it. Prereleases do not update the tap. Any other version does, so a fix for an older version would move the formula back.
- **Release notes**: `dist` puts the section of the version in `CHANGELOG.md` on the page of the release.
- **macOS**: Both architectures are built on a self-hosted Apple silicon Mac, in a fresh VM per job, because GitHub's hosted Macs could not be relied on to take a job. x64 is cross-compiled there, and `.github/build-setup.yml` installs Rust, which that Mac lacks. The attestation of such a build fails `gh attestation verify --deny-self-hosted-runners`.
- **Linux**: Linked statically against musl, so that the age of a distribution's C library does not matter.
- **Accepted risks**: The generated workflow is kept as `dist` writes it, although a workflow of our own could be stricter. It downloads `dist` by version, not by a commit or checksum, and relies on that release being immutable on GitHub. Its token can write to the repository in every job but those that compile `pinv`, also for a pull request from a branch of this repository, though not from a fork. The build jobs can sign attestations while they compile. Tag names go into shell commands as they are, so whoever can push a tag can run code there. `HOMEBREW_TAP_TOKEN` is a second, long-lived token: a fine-grained one with write access to the contents of `princelundgren/homebrew-tap` only. Unpinned Homebrew code runs while it is in the checkout's git config, and whoever can push a branch here can read it and so change what `brew install` gives users. The Mac jobs install Rust with whatever script `sh.rustup.rs` serves then: pinning it would not pin the compiler, since `rust-toolchain.toml` takes `stable`. A fork's pull request can name the self-hosted Mac in a workflow of its own: the runner ends a fork's job before its first step, each job gets a new VM with no route to private networks, and an outside contributor's workflows wait for approval.
- **Upkeep**: `dist generate` writes `.github/workflows/release.yml` from `dist-workspace.toml` and `.github/build-setup.yml`, so changes go there, also the commits its actions are pinned to. A pull request fails when `.github/workflows/release.yml` is out of date. Dependabot leaves the file alone, so a new version of `dist` or of those actions is entered by hand.

## Third-party licenses

- **Picture names**: the [picture library](pictures.md)'s names start from Shopify's product taxonomy, whose MIT notice is part of `about.hbs`.
- **Rust**: `THIRD-PARTY-LICENSES.txt` has the notices of the crates in `pinv` and the server. It is in the container image and in each archive of `pinv`. [`cargo-about`](https://github.com/EmbarkStudios/cargo-about) writes it, from `about.toml` and `about.hbs`.
- **Standard library and musl**: `cargo-about` sees only crates, so their notices are part of `about.hbs`. The libraries inside the standard library are left out: the Rust toolchain lists them in a file of 400 KB, `COPYRIGHT-library.html`.
- **Web app**: The build writes `third-party-licenses.md` for the JavaScript it bundles. It takes a license only from a file in the root of a package, so the texts for the font, Astryx and StyleX are in `web/public/font-and-ui-licenses.txt`. The server serves both with the app.
- **Upkeep**: The file is in the repository, so that neither the release nor the image build has to install `cargo-about`. It is written again for each release, with the command below, and can be behind in between. A warning that a checksum does not match means that a crate changed its license file: read that file, then enter its new SHA-256 in `about.toml`. A license file that `cargo-about` does not recognize gives no warning, only a general text without the copyright line. The second command lists the crates with such a text; their own files must have no copyright line, or they need an entry in `about.toml`. In `third-party-licenses.md`, a package with a heading and no text needs its license in `font-and-ui-licenses.txt`, as does a new font.

```bash
cargo about generate --workspace --all-features --locked --fail about.hbs -o THIRD-PARTY-LICENSES.txt
cargo about generate --workspace --all-features --locked --fail --format json | jq -r '.licenses[] | select(.source_path == null) | .used_by[].crate.name'
```

## Milestones

| Milestone | Scope |
| --- | --- |
| **M1: Foundation** | Repo scaffold, Astryx SPA scaffold, CI, SQLite schema, migrations, FTS5, attachment storage, shared service layer |
| **M2: Custom Fields, API & CLI** | Typed custom fields registry, `/api/v1/*` REST API + OpenAPI 3.1, auth & API keys, `pinv` CLI + `SKILL.md` |
| **M3: Web UI** | Astryx SPA browsing/search/tree views, dynamic typed forms, custom-field Settings editor, API key UI, attachment previews |
| **M4: Portability & Release** | Lossless `.tar.gz` export/import, JSON/CSV export, Homebox CSV importer, multi-arch container image, release binaries |
| **M5: Post-v1 Roadmap** | QR labels, OIDC/header SSO, built-in MCP server, Rust desktop app, native SwiftUI iOS companion |
