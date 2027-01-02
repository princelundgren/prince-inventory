#!/usr/bin/env bash
# Tests scripts/preview.sh against what is already built; see "embed-web" in CI.
set -euo pipefail
# Gives each background preview its own process group, so that SIGINT reaches it as Ctrl-C does.
set -m

cd "$(dirname "$0")/.."
port=8091
work=$(mktemp -d)
pid=

stop_preview() {
    if [[ -n $pid ]]; then
        kill -INT -- "-$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=
    fi
}
cdpath_data=preview-cdpath-$$
trap 'stop_preview; chmod -R u+rwx "$work"; rm -rf "$work" "$cdpath_data"' EXIT

fail() {
    local log=${2:-$work/preview.log}
    echo "FAIL: $1" >&2
    [[ -f $log ]] && cat "$log" >&2
    exit 1
}

# Starts a preview on $work/data, or on $data_dir, and returns once it serves or has stopped.
start_preview() {
    : >"$work/preview.log"
    PREVIEW_DATA_DIR=${data_dir:-$work/data} bash scripts/preview.sh --no-build --port "$port" "$@" \
        >"$work/preview.log" 2>&1 &
    pid=$!
    for _ in {1..300}; do
        grep -q '^Preview: ' "$work/preview.log" && return
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.2
    done
    return 1
}

# A preview that stops on its own, saying $1.
refused() {
    local message=$1
    shift
    if start_preview "$@" || kill -0 "$pid" 2>/dev/null; then fail "$name"; fi
    # No signal to its group, which would stop a server it left behind before a case can see it.
    wait "$pid" 2>/dev/null || true
    grep -q -- "$message" "$work/preview.log" || fail "$name"
}

not_serving() {
    local status=0
    curl --noproxy '*' -s -o /dev/null --max-time 2 "http://localhost:$port" || status=$?
    # 7 is a refused connection; any answer, an error too, means a server is left.
    [[ $status == 7 ]] || fail "$name"
}

item_total() {
    curl --noproxy '*' -fsS -c "$work/cookies" -H 'Content-Type: application/json' \
        -d '{"password":"preview-password"}' "http://localhost:$port/api/v1/auth/login"
    curl --noproxy '*' -fsS -b "$work/cookies" "http://localhost:$port/api/v1/items?limit=1" |
        jq .total
}

target=${CARGO_TARGET_DIR:-$PWD/target}

# A target folder with stand-ins for what the script runs.
stub_target() {
    mkdir -p "$1/debug/examples"
    printf '%s\n' '#!/bin/sh' "$2" >"$1/debug/examples/sample_archive"
    chmod +x "$1/debug/examples/sample_archive"
}

name='refuses port 8080'
port=8080 data_dir=$work/refused refused "the server's own"
[[ ! -e $work/refused ]] || fail "$name"

name='refuses a port that is no port'
for bad in 0 65536 18446744073709559696; do
    port=$bad refused 'from 1 to 65535'
done

name='refuses a data folder that is not empty'
mkdir "$work/kept" && echo mine >"$work/kept/file"
data_dir=$work/kept refused 'is not an empty folder'
[[ $(cat "$work/kept/file") == mine ]] || fail "$name"

name='refuses a data folder that it cannot read'
mkdir "$work/locked" && echo mine >"$work/locked/file" && chmod 300 "$work/locked"
data_dir=$work/locked refused 'cannot read'
chmod 700 "$work/locked"
[[ $(ls "$work/locked") == file ]] || fail "$name"

name='shows the log of a server that stops while starting'
# shellcheck disable=SC2016 # the stub expands $1, not this script
stub_target "$work/broken" ': >"$1"'
printf '#!/bin/sh\necho "the server broke" >&2\nexit 3\n' >"$work/broken/debug/prince-inventory"
chmod +x "$work/broken/debug/prince-inventory"
CARGO_TARGET_DIR=$work/broken refused 'the server broke'
[[ ! -e $work/data ]] || fail "$name"

name='stops the server when the restore fails'
# shellcheck disable=SC2016 # the stub expands $1, not this script
stub_target "$work/junk" 'echo junk >"$1"'
ln -s "$target/debug/prince-inventory" "$work/junk/debug/prince-inventory"
CARGO_TARGET_DIR=$work/junk refused 'curl: (22)'
[[ ! -e $work/data ]] || fail "$name"
not_serving

name='serves the web app built into the server'
assets=(web/dist/assets/*.js)
[[ -f ${assets[0]} ]] || fail "$name"
grep -aFq -- "${assets[0]##*/}" "$target/debug/prince-inventory" || fail "$name"

name='seeds the sample data, past a proxy in the environment'
unset no_proxy NO_PROXY
export http_proxy=http://127.0.0.1:1
start_preview || fail "$name"
unset http_proxy
[[ $(item_total) == 280 ]] || fail "$name"

name='fails when the port is taken'
if PREVIEW_DATA_DIR=$work/second bash scripts/preview.sh --no-build --port "$port" \
    >"$work/second.log" 2>&1; then
    fail "$name" "$work/second.log"
fi
grep -q "port $port is taken" "$work/second.log" || fail "$name" "$work/second.log"
[[ ! -e $work/second ]] || fail "$name" "$work/second.log"

name='cleans up on interrupt'
stop_preview
[[ ! -e $work/data ]] || fail "$name"
not_serving

name='removes the folder behind a linked data folder'
mkdir "$work/real" && ln -s "$work/real" "$work/link"
data_dir=$work/link start_preview || fail "$name"
stop_preview
[[ ! -e $work/real ]] || fail "$name"

name='keeps to the data folder it was given, whatever CDPATH holds'
mkdir -p "$work/cdpath/$cdpath_data" && echo mine >"$work/cdpath/$cdpath_data/file"
CDPATH=$work/cdpath data_dir=$cdpath_data start_preview || fail "$name"
stop_preview
[[ ! -e $cdpath_data ]] || fail "$name"
[[ $(cat "$work/cdpath/$cdpath_data/file") == mine ]] || fail "$name"

name="keeps its data in its own folder, whatever the caller has set"
export PRINCE_INVENTORY_DATABASE_URL=sqlite:///nonexistent/x.db
export PRINCE_INVENTORY_PUBLIC_URL=notaurl
start_preview || fail "$name"
[[ -s $work/data/inventory.db ]] || fail "$name"
stop_preview

echo 'preview.sh: all cases pass'
