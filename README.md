<img src="web/public/logo.svg" alt="" width="96" height="96">

# PrinceInventory

[![CI](https://github.com/princelundgren/prince-inventory/actions/workflows/ci.yml/badge.svg)](https://github.com/princelundgren/prince-inventory/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/princelundgren/prince-inventory)](https://github.com/princelundgren/prince-inventory/releases/latest)

Keeps track of what you own and where it is: the drill in the shed, its serial number, its manual and the page you bought it from. You run it yourself, for one household.

![The list of items, with the locations beside it](docs/images/items.webp)

- **Places inside places:** a box on a shelf in the shed. Moving the box moves what is in it.
- **Your own fields:** voltage, serial number, warranty date. They are typed, so you can filter on them. Nothing reminds you of a date or a low quantity.
- **Files:** manuals, receipts and photos, on the item they belong to.
- **QR labels:** print one, and a phone's camera opens the item.
- **Three ways in:** the web app, the command line `pinv`, and AI apps over MCP.

There are two parts to install. The **server** holds the data and includes the web app. **`pinv`** is the command line, for the terminal and scripts. You need it for backups.

Want to try it first? Open the [live demo](https://princelundgren.github.io/prince-inventory/): it runs in your browser with sample household data, and changes stay in the current tab until you click **Reset demo** or reload.

## Install the server

You need [Docker](https://docs.docker.com/get-started/get-docker/).

```bash
docker run -d --name prince-inventory --restart unless-stopped \
  -p 127.0.0.1:8080:8080 -v prince-inventory:/data \
  ghcr.io/princelundgren/prince-inventory
docker logs prince-inventory
```

The log shows a setup token. Open <http://localhost:8080>, enter it, your name and a password. Under your initials at the top right, **Your account**, you can change your name and password, turn on codes from an authenticator app, and add passkeys at `localhost` or an `https` public URL.

To let others in, open **Household settings → People**, choose **Add person** and send them the link, or let them scan its QR code. It works once, for 24 hours, and they choose their own password. Everyone has the same access. The link holds the address you have the app open at, so open it at one that reaches the server from their device.

This server answers only on the computer it runs on. To use it from a phone or another computer, see [Reach it from other devices](#reach-it-from-other-devices).

### Update the server

[Save a backup](#back-up) first: an older version cannot open a database that a newer one has changed. The server also copies the database before an upgrade changes it, to [go back](#go-back-to-an-earlier-version) with. The [changelog](CHANGELOG.md) says what breaks.

```bash
docker pull ghcr.io/princelundgren/prince-inventory
docker stop prince-inventory
docker rm prince-inventory
```

Then give the `docker run` command again, with the same `-e` settings if you added any. The data is in the volume `prince-inventory`, which `docker rm` leaves alone.

### Go back to an earlier version

Before a new version changes the database, it copies it to `prince-inventory.db.before-NNNN` beside it and keeps the last 3 copies. If the copy fails, the server does not start and the database stays as it was.

A copy holds the database only. Items changed since it was made are lost, and files attached or removed since then are not undone, and the password, sessions, passkeys, codes and API keys go back to what they were then, signed-out and revoked ones included. It is on the same disk as the database, so it is no [backup](#back-up).

Stop the server and list the copies with their dates:

```bash
docker stop prince-inventory
docker rm prince-inventory
docker run --rm -v prince-inventory:/data busybox sh -c 'ls -l /data/prince-inventory.db.before-*'
```

Put one in place of the database, with its number for `NNNN`:

```bash
docker run --rm --user 65532:65532 -v prince-inventory:/data -w /data busybox \
  sh -c 'cp prince-inventory.db.before-NNNN prince-inventory.db && rm -f prince-inventory.db-wal prince-inventory.db-shm'
```

Then give the `docker run` command again, with the earlier version after the image's name, such as `ghcr.io/princelundgren/prince-inventory:0.5.0`.

## Install `pinv`

On macOS or Linux with [Homebrew](https://brew.sh), first remove any copy you installed by hand (`sudo rm /usr/local/bin/pinv`), then install it:

```bash
brew install princelundgren/tap/pinv
```

To update it, run `brew upgrade pinv`. Keep `pinv` at the server's version.

### Install without Homebrew

Choose the build for your computer:

| Computer | Build |
| --- | --- |
| Mac with Apple silicon | `aarch64-apple-darwin` |
| Mac with Intel | `x86_64-apple-darwin` |
| Linux on x64 | `x86_64-unknown-linux-musl` |
| Linux on ARM64 | `aarch64-unknown-linux-musl` |

```bash
build=aarch64-apple-darwin
name="prince-inventory-cli-$build"
curl -fLO "https://github.com/princelundgren/prince-inventory/releases/latest/download/$name.tar.xz"
```

To check first that this repository's release workflow built the file, use the [GitHub CLI](https://cli.github.com):

```bash
gh attestation verify "$name.tar.xz" --repo princelundgren/prince-inventory \
  --signer-workflow princelundgren/prince-inventory/.github/workflows/release.yml
```

Then unpack and install it:

```bash
tar xf "$name.tar.xz"
sudo mkdir -p /usr/local/bin
sudo install "$name/pinv" /usr/local/bin/pinv
pinv --version
```

`pinv` does not update itself. To update it, do the same again. Keep it at the server's version.

### Connect it to the server

1. In the web app, go to **Household settings → API keys** and create a key. The steps below need `write`. `read` can look and export, `write` can also change items, locations, tags, comments and files, and `manage` can also change custom fields and import.
2. Copy the key, which is shown only once, and save it. Paste it after the second command, then press Enter and Ctrl-D:

   ```bash
   mkdir -p ~/.config/pinv
   (umask 077; cat > ~/.config/pinv/token)
   ```

3. Create `~/.config/pinv/config.toml`:

   ```toml
   url = "http://localhost:8080" # or the server's https:// address
   token_file = "token" # beside this file
   ```

4. Try it:

   ```bash
   pinv item add --name "Cordless drill"
   pinv item search drill
   ```

`pinv --help` lists the commands. `PINV_URL` and `PINV_TOKEN` work in place of the two files.

At a terminal, `pinv` asks GitHub at most once a day whether there is a newer version. When there is, [update the server](#update-the-server) too, so that both have the same version. `update_check = false` in the config file or `PINV_NO_UPDATE_CHECK=1` turns that off.

## Connect an AI app

- **One with a terminal**, such as a coding agent: `pinv skill` prints the instructions to give it.
- **One that speaks [MCP](https://modelcontextprotocol.io) over HTTP**: the address is `<server URL>/api/v1/mcp`, with an API key sent as `Authorization: Bearer <key>`. A `read` key can search and read, and a `write` key can also add and change things.

An app in the cloud, such as Claude on a phone, connects from its maker's servers, so your server must be on the internet over HTTPS. Claude connects only to port 443.

## Reach it from other devices

Put a reverse proxy with HTTPS in front of the server. Over plain HTTP, others on the network can read your password.

1. Choose a host name for the server alone, such as `inventory.example.com`, and point it at the computer. Browsers share cookies between the ports of one host name.
2. Remove the container with `docker stop prince-inventory && docker rm prince-inventory`, which keeps the data. Give the `docker run` command again with `-e PRINCE_INVENTORY_PUBLIC_URL=https://inventory.example.com` before the image name. The server refuses host names it does not know.
3. Run the proxy on the same computer. For [Caddy](https://caddyserver.com/docs/automatic-https), which gets the certificate itself when the internet can reach it on ports 80 and 443, this is the whole `Caddyfile`:

   ```
   inventory.example.com {
       reverse_proxy 127.0.0.1:8080
   }
   ```

   Another proxy must pass the `Host` header on, as Caddy does.

Print QR labels from this address: a label holds the address the app was open at.

If the internet can reach it, also limit in the proxy how often one address can call `/api/v1/auth/` and how many connections it can open. The server sees only the proxy's address, so it cannot do that itself, and a stranger who keeps guessing passwords could keep you from signing in.

## Back up

```bash
pinv export --format archive --output "inventory-$(date +%F).tar.gz"
```

The archive has the items, locations, tags, custom fields, comments, files and the names of people, but no passwords, authenticator codes, passkeys or API keys. The server can keep running. Run it on a schedule, and keep copies on another machine.

To restore, start a new server, set a password, create a `manage` key and give it to `pinv`. Then run `pinv import archive <file>`. The inventory must be empty.

`pinv import homebox <file>` adds the items of a CSV file from [Homebox](https://github.com/sysadminsmedia/homebox). `pinv export --format csv --output items.csv` makes a file for a spreadsheet, which cannot be restored.

To copy the files instead, stop the server first, and copy the whole volume.

## Forgot the password, or lost the authenticator app?

If you lost the app, sign in with a passkey, or with a recovery code instead of a code. To replace the app, open **Your account** from the menu under your initials, turn codes off, which takes a recovery code that is not used yet, and turn them on again with the new app. If you cannot sign in, or have no recovery code left to turn codes off, or do not know the password:

```bash
docker exec -it prince-inventory prince-inventory reset-password
```

This asks for a new password, turns your authenticator codes off, removes your passkeys and signs out every browser. API keys keep working, and it lists yours and the people, so that you can look for any you do not know.

Once two or more people can sign in, add your name after `reset-password`. It also brings back a person who was removed.

To remove someone, choose **Remove** under **Household settings → People**. From the server, such as to shut out a person you do not know before they sign in again:

```bash
docker exec -it prince-inventory prince-inventory remove-person <name>
```

It deletes their password, codes, passkeys and API keys and signs them out. It does not remove the only person who can sign in.

## Settings

Set these with `-e` in `docker run`. Without Docker, they work as environment variables too, and all but the password are also options, some with other defaults: see `prince-inventory --help`.

| Variable | Default in the container | Sets |
| --- | --- | --- |
| `PRINCE_INVENTORY_PUBLIC_URL` | none | The addresses the server answers to, each with `https://` or `http://`, separated by commas. It always answers to `localhost` and IP addresses. Passkeys work at `localhost`, and at an `https://` host name listed here whose port matches the browser's, but not at an IP address |
| `PRINCE_INVENTORY_MAX_UPLOAD_BYTES` | `104857600` (100 MiB) | The largest file, in bytes |
| `PRINCE_INVENTORY_MAX_IMPORT_BYTES` | `10737418240` (10 GiB) | The largest archive to restore, in bytes |
| `PRINCE_INVENTORY_ADMIN_PASSWORD` | none | The first password, instead of the setup token, for a person named `admin`; ignored once one is set. It stays readable in `docker inspect` |
| `PRINCE_INVENTORY_BIND` | `0.0.0.0:8080` | The address and port in the container |
| `PRINCE_INVENTORY_DATABASE_URL` | `sqlite:///data/prince-inventory.db` | The database |
| `PRINCE_INVENTORY_ATTACHMENTS_DIR` | `/data/attachments` | The folder for files |

The server runs as user 65532, so a folder mounted at `/data` instead of a volume must belong to that user. It also runs with `--read-only --cap-drop ALL`.

## Build it yourself

To build the image, you need only Docker: `docker build --pull -t ghcr.io/princelundgren/prince-inventory .`

Without Docker, you need Rust, Node.js 26 and pnpm. This makes `target/release/prince-inventory`, with the web app inside, and `target/release/pinv`:

```bash
pnpm --dir web install
pnpm --dir web build
cargo build --release -p prince-inventory-server --features embed-web
cargo build --release -p prince-inventory-cli
```

### Develop

Run the server and the web app in two terminals, and open the address that Vite shows. It passes requests for `/api` to the server.

```bash
cargo run -p prince-inventory-server
pnpm --dir web install && pnpm --dir web dev
```

To work on the web app without running the server, start the in-memory static demo instead:

```bash
pnpm --dir web install && pnpm --dir web dev:demo
```

To try the real server with sample data, `scripts/preview.sh` builds it and starts it at `http://localhost:8090` on a temporary data folder, which it removes when stopped.

To populate a fresh local server with the same 300-item sample dataset (including nested locations, comments, and sample images), start the server with a password set and an empty inventory, configure `pinv` with a `manage` API key, then generate and import the archive:

```bash
cargo run -p prince-inventory-server --example sample_archive -- sample-inventory.tar.gz
pinv import archive sample-inventory.tar.gz
```

[AGENTS.md](AGENTS.md) has the checks to run before a pull request, and [docs/design.md](docs/design.md) says how it works and why, with the alternatives it was compared with. Report bugs in the [issues](https://github.com/princelundgren/prince-inventory/issues).

## License

[MIT](LICENSE). The licenses of the Rust crates are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). Those of the web app's packages are on a running server, at `/third-party-licenses.md` and `/font-and-ui-licenses.txt`.
