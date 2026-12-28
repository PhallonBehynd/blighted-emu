#!/usr/bin/env bash
# package.sh <version> <web address> <output folder>: the Linux package, the installer and the signed list.
# Build the program first: relay/build-launcher.sh linux
set -euo pipefail; umask 022; cd ~/AeternumServer/linux-installer; V=$1 WEB=$2 O=$3; B=$HOME/AeternumServer
T=$(mktemp -d "$B/linux-installer/tmp.XXXX"); trap 'rm -rf "$T"' EXIT; mkdir -p "$O"
cp -a "$B/PhallonWorldLauncher" "$T/PhallonWorldLauncher"; install -m755 "$B/source/target-fix/release/PhallonWorldLauncher" "$T/PhallonWorldLauncher/usr/bin/PhallonWorldLauncher"
chmod -R go=rX,u+rwX "$T/PhallonWorldLauncher"; F=PhallonWorld-Linux-$V.tar.xz
tar -C "$T" --sort=name --owner=0 --group=0 --numeric-owner -c PhallonWorldLauncher | xz -T3 -6 > "$O/$F"
python3 -I - "$WEB" "$B/relay/linux-updates.pub" "$O/PhallonWorld-Linux-Setup.sh" <<'P'
import sys
s=open(__import__('os').environ['INSTALLER_DIR']+'/setup.in.sh').read().replace('@WEB@',sys.argv[1]).replace('@KEY@',open(sys.argv[2]).read().strip()); open(sys.argv[3],'w').write(s)
P
printf '%s\n' "$V" "$F" "$(sha256sum < "$O/$F" | cut -d' ' -f1)" "$(sha256sum < "$O/PhallonWorld-Linux-Setup.sh" | cut -d' ' -f1)" > "$O/linux.txt"
openssl dgst -sha256 -sign "$B/relay/linux-updates.key" -out "$O/linux.txt.sig" "$O/linux.txt"; ls -la "$O"
