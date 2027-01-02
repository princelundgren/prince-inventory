#!/usr/bin/env bash
# Starts PrinceInventory with the sample inventory on this machine, to try a change in a browser.
#
# Usage: scripts/preview.sh [--port N] [--no-build]
#
# PREVIEW_DATA_DIR names an empty or missing folder to keep the data in while it runs; it is
# removed on exit, as the temporary folder used otherwise is.
set -euo pipefail
# With it set, `cd` can go to another folder of the same name, and prints where it went.
unset CDPATH

password=preview-password
port=8090
build=true

die() {
    echo "preview: $*" >&2
    exit 1
}

while [[ $# -gt 0 ]]; do
    case $1 in
        --port)
            # Five digits at most, before arithmetic that would wrap a long number around.
            port=0
            [[ ! ${2-} =~ ^[0-9]{1,5}$ ]] || port=$((10#$2))
            ((port >= 1 && port <= 65535)) || die "--port needs a number from 1 to 65535"
            shift 2
            ;;
        --no-build)
            build=false
            shift
            ;;
        *) die "unknown option '$1'" ;;
    esac
done

[[ $port != 8080 ]] || die "port 8080 is the server's own; choose another"
status=0
curl --noproxy '*' -s -o /dev/null --max-time 2 "http://localhost:$port" || status=$?
[[ $status == 7 ]] || die "port $port is taken; choose another with --port"

root=$(cd "$(dirname "$0")/.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}

if $build; then
    pnpm --dir "$root/web" install --frozen-lockfile
    pnpm --dir "$root/web" build
    cargo build --manifest-path "$root/Cargo.toml" -p prince-inventory-server \
        --features embed-web,rust-embed/debug-embed --bin prince-inventory --example sample_archive
else
    echo "Skipping the build: running what is already built"
fi

server=
data=
# shellcheck disable=SC2329 # run by the EXIT trap
cleanup() {
    if [[ -n $server ]]; then
        kill "$server" 2>/dev/null || true
        wait "$server" 2>/dev/null || true
    fi
    [[ -z $data ]] || rm -rf "$data"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [[ -n ${PREVIEW_DATA_DIR-} ]]; then
    if [[ -e $PREVIEW_DATA_DIR ]]; then
        contents=$(ls -A "$PREVIEW_DATA_DIR") || die "cannot read $PREVIEW_DATA_DIR"
        [[ -d $PREVIEW_DATA_DIR && -z $contents ]] ||
            die "$PREVIEW_DATA_DIR is not an empty folder"
    else
        mkdir -p "$PREVIEW_DATA_DIR"
    fi
    data=$(cd "$PREVIEW_DATA_DIR" && pwd -P)
else
    data=$(mktemp -d)
fi

"$target/debug/examples/sample_archive" "$data/sample.tar.gz"

# Nothing of the caller's setup may point the preview at other data.
for variable in "${!PRINCE_INVENTORY_@}"; do
    unset "$variable"
done
: >"$data/server.log"
PRINCE_INVENTORY_BIND=127.0.0.1:$port \
    PRINCE_INVENTORY_DATABASE_URL=sqlite://$data/inventory.db \
    PRINCE_INVENTORY_ATTACHMENTS_DIR=$data/attachments \
    PRINCE_INVENTORY_ADMIN_PASSWORD=$password \
    RUST_LOG=info \
    "$target/debug/prince-inventory" >"$data/server.log" 2>&1 &
server=$!

# The server logs this once the port is its own, which an answer on the port would not show.
until grep -q 'server listening' "$data/server.log"; do
    if ! kill -0 "$server" 2>/dev/null; then
        cat "$data/server.log" >&2
        die "the server stopped while starting"
    fi
    sleep 0.2
done

api=http://127.0.0.1:$port/api/v1
curl --noproxy '*' -sS --fail-with-body -c "$data/cookies" -H 'Content-Type: application/json' \
    -d "{\"password\":\"$password\"}" "$api/auth/login"
curl --noproxy '*' -sS --fail-with-body -b "$data/cookies" -H 'Content-Type: application/gzip' \
    -X PUT --data-binary "@$data/sample.tar.gz" "$api/import/archive"

echo "Preview: http://localhost:$port"
echo "Sign in as admin with the password $password. Ctrl-C stops it and removes its data."
status=0
wait "$server" || status=$?
cat "$data/server.log" >&2
exit "$status"
