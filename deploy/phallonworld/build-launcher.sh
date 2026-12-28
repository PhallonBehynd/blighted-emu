#!/usr/bin/env bash
# Tests the launcher and builds the Windows installer with PhallonWorld filled in.
source ~/AeternumServer/aeternum.sh; set +e; umask 077
I=localhost/phallon-launcher-build; code=$(sed -n 's/^PHALLON_INVITE_CODE="\(.*\)"$/\1/p' "$ONLINE_FILE")
run() { podman run --rm --userns=keep-id --security-opt label=disable -v "$BASE:$BASE" -w "$SRC/bins/launcher" -e HOME="$BASE/build-cache" -e CARGO_HOME="$BASE/build-cache/cargo" -e PATH=/usr/local/cargo/bin:/usr/bin:/bin -e CARGO_BUILD_JOBS="$J" "$@"; }
case "$1" in
test) J=6 run $I sh -c "cd $SRC && cargo fmt -p launcher -p nw-login -p nw-protocol -p nw-rep-client && cargo test --release --locked -p launcher --lib --target-dir $SRC/target-fix" 2>&1 | grep -vE '^test .* ok$|Compiling|Download'; echo "TEST exit=${PIPESTATUS[0]}";;
win) J=8 run -e CARGO_TARGET_DIR="$SRC/target-win" -e NW_LAUNCHER_BUILT_IN_SERVER=phallonworld.example -e NW_LAUNCHER_BUILT_IN_NAME=PhallonWorld -e NW_LAUNCHER_BUILT_IN_INVITE="$code" localhost/phallon-win-build cargo tauri build --target x86_64-pc-windows-gnu --bundles nsis --config "$BASE/relay/phallon.conf.json" -- --locked 2>&1 | grep -v Compiling; echo "WIN exit=${PIPESTATUS[0]}";;
esac
