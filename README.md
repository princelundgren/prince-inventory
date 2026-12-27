<img src="web/public/logo.svg" alt="" width="96" height="96">

# PrinceInventory

[![CI](https://github.com/princelundgren/prince-inventory/actions/workflows/ci.yml/badge.svg)](https://github.com/princelundgren/prince-inventory/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A self-hosted, single-household inventory server, CLI (`pinv`), and optional embedded React web UI built in Rust with SQLite storage.

## Why PrinceInventory

- **Minimal core schema + typed custom fields**: Store items, nested locations, tags, and content-addressed attachments while defining domain-specific attributes (tools, hardware, SBCs, consumables, purchases) as typed custom fields instead of hard-coded columns. They are only recorded: nothing reminds you of an expiry date, the end of a warranty or a low quantity.
- **Single binary**: One Rust server binary (`prince-inventory`) serves the REST API, SQLite database, and optionally embeds the compiled SPA via `--features embed-web`.
- **CLI-first for humans and AI agents**: `pinv` shares domain types and the async HTTP client with the server, supports `--json` (with `--dry-run` and `--yes` for commands that write), and avoids passing raw tokens on argv (`PINV_TOKEN`, `--token-file` or the config file).
- **QR labels**: The web UI prints labels, and scanning one with a phone's camera opens its item.
- **Portable backups**: `pinv export` saves a lossless `.tar.gz` of items, hierarchy, tags, custom-field definitions, and attachments, their records as JSON, or the items as CSV for a spreadsheet. `pinv import` restores the archive into an empty inventory, or adds the items of a CSV file from Homebox. The API does the same.

See [docs/design.md](docs/design.md) for the alternatives comparison and architecture decisions.

## Getting Started

To build from source: Rust stable toolchain (`rust-toolchain.toml`), Node.js, and `pnpm`.

### Run it in a container

```bash
docker run -d --name prince-inventory -p 127.0.0.1:8080:8080 -v prince-inventory:/data \
  ghcr.io/princelundgren/prince-inventory
docker logs prince-inventory # shows the setup token
```

Each release publishes the image, for `linux/amd64` and `linux/arm64`. To run a checkout, build it with `docker build --pull -t ghcr.io/princelundgren/prince-inventory .`. It holds the server and the web UI; the database and the attachments are in `/data`. The server runs as user 65532, so a folder mounted there instead of a volume must belong to that user. It needs no other writable path and no capabilities: `--read-only --cap-drop ALL` works. The options below are set as environment variables, and `docker exec -it prince-inventory prince-inventory reset-password` changes the password. A password given as `PRINCE_INVENTORY_ADMIN_PASSWORD` stays readable in `docker inspect`; the setup token does not have that problem.

To reach it from other machines, put a proxy with HTTPS in front and set `PRINCE_INVENTORY_PUBLIC_URL`: over plain HTTP, others on the network can read the password and the session. If the internet can reach it, let the proxy limit the requests to `/api/v1/auth/` and the connections from each address. The server cannot, since all requests come from the proxy, and a stranger who keeps sending wrong passwords or holding connections open would keep you out.

### Run the server

```bash
cargo run -p prince-inventory-server
```

Defaults: `--bind 127.0.0.1:8080` (`PRINCE_INVENTORY_BIND`), `--database-url sqlite://prince-inventory.db` (`PRINCE_INVENTORY_DATABASE_URL`), `--attachments-dir attachments` (`PRINCE_INVENTORY_ATTACHMENTS_DIR`), `--max-upload-bytes 104857600` (`PRINCE_INVENTORY_MAX_UPLOAD_BYTES`, 100 MiB), and `--max-import-bytes 10737418240` (`PRINCE_INVENTORY_MAX_IMPORT_BYTES`, 10 GiB) for restoring an archive. The server answers to `localhost` and to IP addresses. To reach it by another host name, give its URL with `--public-url https://inventory.example.com` (`PRINCE_INVENTORY_PUBLIC_URL`, several separated by commas), behind a proxy that passes `Host` on too. On Unix the database files are readable by their owner only: the server sets that at startup, and does not start if it cannot. The attachments directory is created readable by its owner only, and only one server at a time can use it. At startup the server removes temporary files and the files its database recorded as left over, never one it does not know.

### Back up and upgrade

`pinv export` saves the inventory with its files in one archive while the server runs, and refuses to replace a file. The password and the API keys are not in it. Run it on a schedule, and keep copies on another machine:

```bash
pinv export --format archive --output "inventory-$(date +%F).tar.gz"
```

To copy the files instead, stop the server first, then copy the database, a `-wal` file beside it if there is one, and the attachments directory together. A copy made while the server runs can lack the newest records, which may be in the `-wal` file only, or be damaged by a write in the middle of it.

Export before an upgrade: an older server does not start with a database that a newer one has changed.

### The admin password

The API is closed: apart from health and signing in, every request needs the admin's session or an API key. While no password is set, `PRINCE_INVENTORY_ADMIN_PASSWORD` sets it at startup; it is ignored once one is set. Without it, the server prints a setup token to standard error, and `POST /api/v1/auth/setup` takes `{"token": "...", "password": "..."}`. A password has at least 12 characters and at most 1024 bytes.

To change it, or when it is lost, run `prince-inventory reset-password` against the same database (`cargo run -p prince-inventory-server -- reset-password`). It asks for the new one, or takes one line of standard input, works while the server runs, ends every session and lists the API keys, which stay valid.

Browsers share cookies between the ports of a host, so give the server a host name of its own. Someone who keeps sending wrong passwords can keep sign-in busy while they do; sessions and keys keep working.

### API keys

Sign in, type `{"password": "..."}` and press Ctrl-D, then create a key with the scope `read`, `write` or `manage`:

```bash
curl -c cookies.txt --json @- http://127.0.0.1:8080/api/v1/auth/login
curl -b cookies.txt --json '{"name": "laptop", "scope": "write"}' http://127.0.0.1:8080/api/v1/api-keys
curl -b cookies.txt -X POST http://127.0.0.1:8080/api/v1/auth/logout
```

The answer holds the token, which is not shown again. Send it as `Authorization: Bearer <token>`. `GET /api/v1/api-keys` lists the keys and `DELETE /api/v1/api-keys/{id}` revokes one, with a session only.

### Use `pinv`

[Each release](https://github.com/princelundgren/prince-inventory/releases) has `pinv` for macOS and Linux. This downloads the one for a Mac with Apple silicon; for another system, put `x86_64-apple-darwin`, `aarch64-unknown-linux-musl` or `x86_64-unknown-linux-musl` in the name:

```bash
archive=prince-inventory-cli-aarch64-apple-darwin.tar.xz
curl -fL --remote-name-all "https://github.com/princelundgren/prince-inventory/releases/latest/download/$archive"{,.sha256}
shasum -a 256 -c "$archive.sha256"
gh attestation verify "$archive" --repo princelundgren/prince-inventory \
  --signer-workflow princelundgren/prince-inventory/.github/workflows/release.yml
tar xf "$archive"
```

The checksum (`sha256sum -c` where there is no `shasum`) finds a damaged download; the attestation shows that this repository's release workflow built the file. The Linux binaries are static, so they run on any distribution. From a checkout:

```bash
cargo run -p prince-inventory-cli -- --json status
```

The commands are `status`, `item`, `location`, `tag`, `field`, `attach` (the files of items and locations), `export`, `import` and `skill`; `pinv <command> --help` lists its actions, and `pinv <command> <action> --help` the options of one. `pinv skill` prints instructions for AI agents, with examples, exit codes and error format, without a server.

`pinv` takes the server URL from `--url`, `PINV_URL` or `url` in its config file, else it uses `http://127.0.0.1:8080`. It takes the token from `--token-file`, `PINV_TOKEN` or `token_file` in the config file, in that order. A proxy set with `HTTP_PROXY` or `ALL_PROXY` can read the token on its way to an `http://` server, except at `localhost` or a loopback address: use `https://`, or name the server in `NO_PROXY`.

The config file is `$XDG_CONFIG_HOME/pinv/config.toml`, by default `~/.config/pinv/config.toml`:

```toml
url = "https://inventory.example.com"
token_file = "token" # relative to this file's folder
```

`token_file` needs a `url` beside it, and its token is sent to that URL only. Keep the token file readable by you alone (`chmod 600`).

### Connect an AI client

An AI app that speaks the [Model Context Protocol](https://modelcontextprotocol.io) over HTTP can use the inventory at `<server URL>/api/v1/mcp`. Give it an API key with the scope `read` to search and read, or `write` to also add and change things, sent as `Authorization: Bearer <token>`. The server answers only to a host name it knows, so one behind a domain name needs `--public-url` or `PRINCE_INVENTORY_PUBLIC_URL`. Apps in the cloud, such as Claude on a phone, connect from their maker's servers, so for them the server must be open to the internet over HTTPS. Claude needs it on port 443.

### Run the web UI in development

```bash
pnpm --dir web install
pnpm --dir web dev
```

The Vite dev server proxies `/api` requests to `http://127.0.0.1:8080`.

The TypeScript client is generated from `web/openapi.json`. After a change to the API, or to the version of the server, update that file; `cargo test` fails until you do:

```bash
cargo run -p prince-inventory-server -- openapi > web/openapi.json
```

### Build with the embedded web UI

```bash
pnpm --dir web build
cargo build --release -p prince-inventory-server --features embed-web
```

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir web typecheck
pnpm --dir web test
pnpm --dir web build
pnpm --dir web exec astryx doctor --built dist
```

## Status and Contributing

This project is under early development (see [GitHub Issues](https://github.com/princelundgren/prince-inventory/issues) for M1–M5 milestones). Pull requests and bug reports are welcome.

Licensed under the [MIT License](LICENSE). The licenses of the Rust crates it uses are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), and those of the web app's packages at `/third-party-licenses.md` and `/font-and-ui-licenses.txt` on a running server.
