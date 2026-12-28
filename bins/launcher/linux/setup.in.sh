#!/usr/bin/env bash
# PhallonWorld for Linux: checks this PC, installs what is missing, Proton and the launcher.
#   bash PhallonWorld-Linux-Setup.sh              install or repair
#   bash PhallonWorld-Linux-Setup.sh --check      only look, change nothing
#   bash PhallonWorld-Linux-Setup.sh --uninstall  remove it again
# Everything goes into your home folder. The password is asked only when your Linux lacks a program or library.
# License: GPL-3.0-or-later.
set -uo pipefail
export LC_ALL=C

WEB="@WEB@"                                   # where the launcher and its list are
KEY='@KEY@'
HOME_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/PhallonWorld"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
BIN="$HOME/.local/bin"
GE=https://github.com/GloriousEggroll/proton-ge-custom/releases/download
# name | address | SHA-256 | lowest glibc | lowest Python 3
PROTON_NEW="GE-Proton11-18-x86_64|$GE/GE-Proton11-18/GE-Proton11-18-x86_64.tar.gz|126ce7ac065fed9a239e1190e518d065db92ddd62ef37adbb07d4c4f77a221ce|2.38|12"
PROTON_OLD="GE-Proton10-34|$GE/GE-Proton10-34/GE-Proton10-34.tar.gz|51c580b66a833c73998fe00f0717eeac57197654040a2f2ed5189e3ee68d773d|2.29|9"
LOWEST_GLIBC=2.35                             # the launcher's own need
NEEDED_MB=4000

# library | apt | dnf | pacman | zypper
LIBRARIES='libX11.so.6|libx11-6|libX11|libx11|libX11-6
libX11-xcb.so.1|libx11-xcb1|libX11-xcb|libx11|libX11-xcb1
libxcb.so.1|libxcb1|libxcb|libxcb|libxcb1
libXext.so.6|libxext6|libXext|libxext|libXext6
libXfixes.so.3|libxfixes3|libXfixes|libxfixes|libXfixes3
libXcursor.so.1|libxcursor1|libXcursor|libxcursor|libXcursor1
libXi.so.6|libxi6|libXi|libxi|libXi6
libXrandr.so.2|libxrandr2|libXrandr|libxrandr|libXrandr2
libXcomposite.so.1|libxcomposite1|libXcomposite|libxcomposite|libXcomposite1
libXrender.so.1|libxrender1|libXrender|libxrender|libXrender1
libXinerama.so.1|libxinerama1|libXinerama|libxinerama|libXinerama1
libXxf86vm.so.1|libxxf86vm1|libXxf86vm|libxxf86vm|libXxf86vm1
libGL.so.1|libgl1|libglvnd-glx|libglvnd|libglvnd
libEGL.so.1|libegl1|libglvnd-egl|libglvnd|libglvnd
libGLESv2.so.2|libgles2|libglvnd-gles|libglvnd|libglvnd
libgbm.so.1|libgbm1|mesa-libgbm|mesa|libgbm1
libdrm.so.2|libdrm2|libdrm|libdrm|libdrm2
libvulkan.so.1|libvulkan1|vulkan-loader|vulkan-icd-loader|libvulkan1
libva.so.2|libva2|libva|libva|libva2
libva-drm.so.2|libva-drm2|libva|libva|libva-drm2
libva-x11.so.2|libva-x11-2|libva|libva|libva-x11-2
libvdpau.so.1|libvdpau1|libvdpau|libvdpau|libvdpau1
libwayland-client.so.0|libwayland-client0|libwayland-client|wayland|libwayland-client0
libwayland-cursor.so.0|libwayland-cursor0|libwayland-cursor|wayland|libwayland-cursor0
libwayland-egl.so.1|libwayland-egl1|libwayland-egl|wayland|libwayland-egl1
libasound.so.2|libasound2|alsa-lib|alsa-lib|libasound2
libpulse.so.0|libpulse0|pulseaudio-libs|libpulse|libpulse0
libglib-2.0.so.0|libglib2.0-0|glib2|glib2|libglib-2_0-0
libgobject-2.0.so.0|libglib2.0-0|glib2|glib2|libgobject-2_0-0
libgio-2.0.so.0|libglib2.0-0|glib2|glib2|libgio-2_0-0
libusb-1.0.so.0|libusb-1.0-0|libusb1|libusb|libusb-1_0-0
libfontconfig.so.1|libfontconfig1|fontconfig|fontconfig|fontconfig
libfreetype.so.6|libfreetype6|freetype|freetype2|libfreetype6
libfribidi.so.0|libfribidi0|fribidi|fribidi|libfribidi0
libharfbuzz.so.0|libharfbuzz0b|harfbuzz|harfbuzz|libharfbuzz0
libcom_err.so.2|libcom-err2|libcom_err|e2fsprogs|libcom_err2
libgnutls.so.30|libgnutls30|gnutls|gnutls|libgnutls30
libgpg-error.so.0|libgpg-error0|libgpg-error|libgpg-error|libgpg-error0'
TOOLS='certificates|ca-certificates|ca-certificates|ca-certificates|ca-certificates-mozilla
bwrap|bubblewrap|bubblewrap|bubblewrap|bubblewrap
curl|curl|curl|curl|curl
tar|tar|tar|tar|tar
gzip|gzip|gzip|gzip|gzip
xz|xz-utils|xz|xz|xz
openssl|openssl|openssl|openssl|openssl
python3|python3|python3|python|python3'

if [ -t 1 ]; then B=$'\e[1m' G=$'\e[32m' Y=$'\e[33m' R=$'\e[31m' N=$'\e[0m'; else B='' G='' Y='' R='' N=''; fi
step() { printf '\n%s%s%s\n' "$B" "$*" "$N"; }
ok() { printf '  %sOK%s   %s\n' "$G" "$N" "$*"; }
note() { printf '  %sNOTE%s %s\n' "$Y" "$N" "$*"; }
stop() { printf '\n  %sSTOP%s %s\n\n' "$R" "$N" "$*"; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }
at_least() { [ "$(printf '%s\n%s\n' "$2" "$1" | sort -V | head -1)" = "$2" ]; } # version $1 >= $2
ask() { # yes or no; no without a terminal
  local answer
  [ "${YES:-}" = 1 ] && return 0
  { read -r -p "  $* [y/n] " answer </dev/tty; } 2>/dev/null || return 1
  [[ "$answer" == [yY]* ]]
}

# ---- What this PC is --------------------------------------------------------------------------
look_at_system() {
  [ "$(uname -s)" = Linux ] || stop "This installer is for Linux."
  [ "$(uname -m)" = x86_64 ] || stop "New World needs a 64-bit Intel or AMD processor. This PC has: $(uname -m)."
  [ "$(id -u)" != 0 ] || [ "${ROOT_OK:-}" = 1 ] || stop "Start this as your normal user, without sudo."
  local file=/etc/os-release; [ -r $file ] || file=/usr/lib/os-release
  [ -r $file ] || stop "I cannot tell which Linux this is (no os-release file)."
  value() { sed -n "s/^$1=//p" $file | head -1 | tr -d "\"'"; }
  NAME_OF=$(value PRETTY_NAME) ID=$(value ID) LIKE=$(value ID_LIKE)
  case " $ID $LIKE " in
    *" nixos "*) stop "NixOS keeps its libraries in its own way, so this installer does not work there." ;;
    *" alpine "*) stop "Alpine has no glibc, which the launcher and Proton need." ;;
  esac
  GLIBC=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk_free_last); [ "$GLIBC" ] || stop "No glibc found, which the launcher and Proton need."
  MANAGER=none
  case " $ID $LIKE " in
    *" debian "* | *" ubuntu "*) MANAGER=apt ;;
    *" fedora "* | *" rhel "*) MANAGER=dnf ;;
    *" arch "*) MANAGER=pacman ;;
    *suse*) MANAGER=zypper ;;
  esac
  # A system whose own files are fixed (SteamOS, Bazzite, Silverblue): nothing is installed into it.
  FIXED=no
  if [ "$ID" = steamos ] || [ -e /run/ostree-booted ] || have transactional-update; then FIXED=yes; fi
  ok "$NAME_OF, glibc $GLIBC$([ $FIXED = yes ] && echo ", fixed system files")"
  at_least "$GLIBC" $LOWEST_GLIBC || stop "This Linux is too old: the launcher needs glibc $LOWEST_GLIBC or newer (Ubuntu 22.04, Debian 12, Fedora 36, or later)."
}
awk_free_last() { local line; read -r line; printf '%s' "${line##* }"; }

# ---- Programs and libraries -------------------------------------------------------------------
library_there() {
  local dir
  local line
  while read -r line; do [[ "$line" == "$1 ("*x86-64* ]] && return 0; done <<<"$KNOWN_LIBRARIES"
  for dir in /usr/lib64 /usr/lib/x86_64-linux-gnu; do [ -e "$dir/$1" ] && return 0; done
  return 1
}
certificates_there() {
  local file; for file in /etc/ssl/certs/ca-certificates.crt /etc/pki/tls/certs/ca-bundle.crt /etc/ssl/ca-bundle.pem; do [ -s $file ] && return 0; done; return 1
}
find_missing() { # fills MISSING (what) and PACKAGES (names for this Linux)
  local what apt dnf pacman zypper name; MISSING=() PACKAGES=()
  hash -r; KNOWN_LIBRARIES=$(/sbin/ldconfig -p 2>/dev/null || ldconfig -p 2>/dev/null)
  while IFS='|' read -r what apt dnf pacman zypper; do
    case "$what" in certificates) certificates_there && continue ;; *.so.*) library_there "$what" && continue ;; *) have "$what" && continue ;; esac
    MISSING+=("$what")
    [ "$MANAGER" = none ] || name=${!MANAGER}
    case " ${PACKAGES[*]-} " in *" ${name:-} "*) ;; *) [ -z "${name:-}" ] || PACKAGES+=("$name") ;; esac
  done <<<"$TOOLS"$'\n'"$LIBRARIES"
}
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; elif have sudo; then sudo "$@"; elif have pkexec; then pkexec "$@"; else su -c "$(printf '%q ' "$@")"; fi; }
install_packages() {
  case $MANAGER in
    apt)
      as_root apt-get update || return 1
      local index # Ubuntu 24.04 and Debian 13 renamed some libraries (libasound2t64)
      for index in "${!PACKAGES[@]}"; do
        apt-cache show "${PACKAGES[index]}t64" >/dev/null 2>&1 && PACKAGES[index]+=t64
      done
      as_root apt-get install -y --no-install-recommends "${PACKAGES[@]}" ;;
    dnf) as_root dnf install -y "${PACKAGES[@]}" ;;
    pacman) as_root pacman -S --needed --noconfirm "${PACKAGES[@]}" || { note "If it says a package was not found, update your system first: sudo pacman -Syu"; return 1; } ;;
    zypper) as_root zypper --non-interactive install --no-recommends "${PACKAGES[@]}" ;;
  esac
}
programs() {
  step "2. Programs and libraries"
  find_missing
  if [ ${#MISSING[@]} = 0 ]; then ok "Everything needed is there"; return; fi
  note "Missing: ${MISSING[*]}"
  if [ "$CHECK" = 1 ]; then [ $FIXED = no ] && [ $MANAGER != none ] && note "The installer would add: ${PACKAGES[*]}"; return; fi
  [ $FIXED = no ] || stop "Your system's own files are fixed, so I do not add to them. Update your system, then start this again."
  [ $MANAGER != none ] || stop "I do not know this Linux's package program. Install what is missing with it, then start this again."
  ask "Install these packages with $MANAGER? ${PACKAGES[*]}" || stop "Nothing was installed. PhallonWorld needs them."
  install_packages || stop "The packages could not be installed. The lines above say why."
  find_missing
  [ ${#MISSING[@]} = 0 ] || stop "Still missing after the install: ${MISSING[*]}"
  ok "Installed"
}

# ---- The sandbox: the game sees the server's address in place of Amazon's, the rest of the PC does not ----
sandbox_works() { bwrap --dev-bind / / --tmpfs /tmp true >/dev/null 2>&1; }
sandbox() {
  step "3. The game's sandbox"
  have bwrap || { note "bwrap is missing (see above)"; return; }
  if sandbox_works; then ok "Works"; return; fi
  if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null)" = 1 ] && [ $MANAGER = apt ]; then
    note "Ubuntu blocks bwrap, the small program that gives the game its private network view."
    [ "$CHECK" = 1 ] && { note "The installer would ask to add one AppArmor rule for it."; return; }
    echo "       I can add a rule that lets bwrap work: /etc/apparmor.d/phallonworld-bwrap"
    echo "       This lifts Ubuntu's block for every program that uses bwrap, not only this game."
    ask "Add the rule?" || stop "Without it the game cannot start."
    printf '%s\n' 'abi <abi/4.0>,' 'include <tunables/global>' '' 'profile phallonworld-bwrap /usr/bin/bwrap flags=(unconfined) {' '  userns,' '}' |
      as_root tee /etc/apparmor.d/phallonworld-bwrap >/dev/null && as_root apparmor_parser -r /etc/apparmor.d/phallonworld-bwrap
    sandbox_works && { ok "Works now"; return; }
  fi
  if [ "$CHECK" = 1 ]; then note "bwrap does not work: $(bwrap --dev-bind / / true 2>&1 | head -1)"; else stop "bwrap does not work on this PC: $(bwrap --dev-bind / / true 2>&1 | head -1)"; fi
}

# ---- Steam, the game and the graphics driver ---------------------------------------------------
install_steam() { # Valve's own package; the App Center of Ubuntu gives a Snap, which the game cannot reach
  local dir good=1; dir=$(mktemp -d) || return 1; chmod 755 "$dir"
  curl -fL --retry 3 --connect-timeout 20 --progress-bar -o "$dir/steam.deb" https://repo.steampowered.com/steam/archive/stable/steam_latest.deb && chmod 644 "$dir/steam.deb" &&
    as_root dpkg --add-architecture i386 && as_root apt-get update && as_root apt-get install -y "$dir/steam.deb" && good=0
  rm -rf "$dir"; return $good
}
steam_program() { local file; for file in /usr/games/steam /usr/bin/steam /usr/lib/steam/steam; do [ -x $file ] && return 0; done; return 1; }
steam_and_game() {
  step "4. Steam and New World"
  local dir library list game=""; STEAM=""
  for dir in "$HOME/.local/share/Steam" "$HOME/.steam/steam" "$HOME/.steam/debian-installation"; do
    [ -f "$dir/steamapps/libraryfolders.vdf" ] && { STEAM=$(readlink -f "$dir"); break; }
  done
  if [ -z "$STEAM" ]; then
    if steam_program; then note "Steam is installed but was not used yet. Open it, sign in, then install New World: Aeternum from your library."
    elif [ $MANAGER = apt ] && [ $FIXED = no ] && [ "$CHECK" = 0 ] && ask "Steam is missing (a Snap or Flatpak Steam does not work with this). Install Valve's own Steam package?"; then
      install_steam || stop "Steam could not be installed. The lines above say why."
      ok "Steam is installed. Open it, sign in, then install New World: Aeternum from your library."; return
    elif [ -d "$HOME/.var/app/com.valvesoftware.Steam" ]; then note "You have Steam from Flatpak. The game cannot reach that Steam from outside. Install the normal Steam package from your Linux too."
    elif [ -d "$HOME/snap/steam" ]; then note "You have Steam from Snap. The game cannot reach that Steam from outside. Install the .deb from store.steampowered.com."
    else note "Steam was not found. Install it, sign in once, then install New World: Aeternum from your library."; fi
    note "You can finish this installation now and do that afterwards."; return
  fi
  ok "Steam: $STEAM"
  list=$(sed -n 's/^[[:space:]]*"path"[[:space:]]*"\(.*\)"$/\1/p' "$STEAM/steamapps/libraryfolders.vdf")
  while read -r library; do [ -f "$library/steamapps/common/New World/Bin64/NewWorld.exe" ] && game=$library; done <<<"$STEAM"$'\n'"$list"
  if [ "$game" ]; then ok "New World: $game/steamapps/common/New World"
  else note "New World is not installed in Steam yet. Install it there and let it update fully before you press Play. If Steam says it is not for your system: right click the game, Properties, Compatibility, and choose a Proton version."; fi
  if compgen -G '/usr/share/vulkan/icd.d/*.json' >/dev/null || compgen -G '/etc/vulkan/icd.d/*.json' >/dev/null; then ok "Vulkan graphics driver"
  else note "No Vulkan graphics driver found, and the game needs one. AMD and Intel: mesa-vulkan-drivers (Arch: vulkan-radeon or vulkan-intel). NVIDIA: its own driver."; fi
}

# ---- Proton ------------------------------------------------------------------------------------
fetch() { # address, file, SHA-256: a stopped download goes on where it was
  local try
  for try in 1 2; do
    local done=0; curl -fL --retry 3 --connect-timeout 20 -C - --progress-bar -o "$2.part" "$1" && done=1
    [ -s "$2.part" ] || return 1
    if [ "$(sha256sum <"$2.part")" = "$3  -" ]; then mv -f "$2.part" "$2"; return 0; fi
    [ $done = 1 ] || [ $try = 2 ] || { sleep 1; continue; }
    [ $done = 1 ] || return 1 # stopped halfway: the next start goes on from here
    rm -f "$2.part"
  done
  echo "  The file is not the one it should be, so it was thrown away: $1"; return 1
}
choose_proton() {
  local minor; minor=$(python3 -c 'import sys; print(sys.version_info[1])' 2>/dev/null || echo 0)
  local build lowest_glibc lowest_python
  for build in "$PROTON_NEW" "$PROTON_OLD"; do
    IFS='|' read -r PROTON_NAME PROTON_URL PROTON_SUM lowest_glibc lowest_python <<<"$build"
    at_least "$GLIBC" "$lowest_glibc" && [ "$minor" -ge "$lowest_python" ] && return 0
  done
  return 1
}
proton() {
  step "5. Proton (runs the Windows game)"
  choose_proton || { [ "$CHECK" = 1 ] && { note "Python 3 is missing or too old for Proton"; return; }; stop "Python 3 is missing or too old for Proton."; }
  local dir there=""
  for dir in "$HOME_DIR/protons" "${STEAM:-/nowhere}/compatibilitytools.d" "$HOME/.steam/root/compatibilitytools.d"; do
    [ -x "$dir/$PROTON_NAME/proton" ] && { there=$dir/$PROTON_NAME; break; }
  done
  if [ -z "$there" ]; then
    [ "$CHECK" = 1 ] && { note "The right one for this PC, $PROTON_NAME, is not here. The installer would download it (about 600 MB)."; return; }
    mkdir -p "$HOME_DIR/protons" || stop "Cannot write to $HOME_DIR."
    local free; free=$(df -Pm "$HOME_DIR" | tail -1 | { read -r _ _ _ free _; echo "$free"; })
    [ "$free" -ge $NEEDED_MB ] || stop "Not enough free space: $NEEDED_MB MB are needed in $HOME_DIR, $free MB are free."
    echo "  Downloading $PROTON_NAME, about 600 MB"
    fetch "$PROTON_URL" "$HOME_DIR/protons/download.tar.gz" "$PROTON_SUM" || stop "Proton could not be downloaded. Start this again: it goes on where it stopped."
    echo "  Unpacking"
    rm -rf "$HOME_DIR/protons/new"; mkdir "$HOME_DIR/protons/new"
    tar -xzf "$HOME_DIR/protons/download.tar.gz" -C "$HOME_DIR/protons/new" && [ -x "$HOME_DIR/protons/new/$PROTON_NAME/proton" ] || stop "Proton could not be unpacked."
    mv "$HOME_DIR/protons/new/$PROTON_NAME" "$HOME_DIR/protons/" && rm -rf "$HOME_DIR/protons/new" "$HOME_DIR/protons/download.tar.gz"
    there=$HOME_DIR/protons/$PROTON_NAME
  fi
  ok "$there"
  [ "$CHECK" = 1 ] || { mkdir -p "$HOME_DIR"; ln -sfn "$there" "$HOME_DIR/proton"; }
}

# ---- The launcher ------------------------------------------------------------------------------
read_list() { # the signed list of the newest launcher: VERSION FILE SUM SCRIPT_SUM
  local dir good=1; dir=$(mktemp -d) || return 1
  curl -fsS --connect-timeout "$1" -m "$((2 * $1))" -o "$dir/list" "$WEB/linux.txt" && curl -fsS --connect-timeout "$1" -m "$((2 * $1))" -o "$dir/sig" "$WEB/linux.txt.sig" &&
    printf '%s\n' "$KEY" >"$dir/key" && openssl dgst -sha256 -verify "$dir/key" -signature "$dir/sig" "$dir/list" >/dev/null 2>&1 && good=0
  if [ $good = 0 ]; then { read -r VERSION; read -r FILE; read -r SUM; read -r SCRIPT_SUM; } <"$dir/list"; fi
  rm -rf "$dir"; return $good
}
get_launcher() { # downloads and puts in place; the old one stays until the new one is whole
  mkdir -p "$HOME_DIR" && fetch "$WEB/$FILE" "$HOME_DIR/launcher.tar.xz" "$SUM" || return 1
  rm -rf "$HOME_DIR/launcher.new"; mkdir "$HOME_DIR/launcher.new"
  tar -xJf "$HOME_DIR/launcher.tar.xz" -C "$HOME_DIR/launcher.new" --strip-components=1 && [ -x "$HOME_DIR/launcher.new/AppRun" ] || return 1
  fetch "$WEB/PhallonWorld-Linux-Setup.sh" "$HOME_DIR/setup.sh.new" "$SCRIPT_SUM" || return 1
  rm -rf "$HOME_DIR/launcher.old"; [ ! -d "$HOME_DIR/launcher" ] || mv "$HOME_DIR/launcher" "$HOME_DIR/launcher.old"
  mv "$HOME_DIR/launcher.new" "$HOME_DIR/launcher" && chmod +x "$HOME_DIR/setup.sh.new" && mv -f "$HOME_DIR/setup.sh.new" "$HOME_DIR/setup.sh" && echo "$VERSION" >"$HOME_DIR/version"
  rm -rf "$HOME_DIR/launcher.old" "$HOME_DIR/launcher.tar.xz"
}
launcher() {
  step "6. The PhallonWorld launcher"
  have curl && have openssl || { note "curl and openssl are needed first"; return; }
  read_list 15 || stop "The launcher list could not be read from the server, or its signature is wrong. Check your internet connection and try again."
  if [ "$CHECK" = 1 ]; then ok "Version $VERSION is ready to download (installed: $(cat "$HOME_DIR/version" 2>/dev/null || echo none))"; return; fi
  get_launcher || stop "The launcher could not be installed."
  mkdir -p "$APPS" "$BIN"
  ln -sfn "$HOME_DIR/setup.sh" "$BIN/phallonworld"
  cat >"$APPS/phallonworld.desktop" <<E
[Desktop Entry]
Type=Application
Name=PhallonWorld
Comment=Play on PhallonWorld
Exec="$HOME_DIR/setup.sh" --start
Icon=$HOME_DIR/launcher/PhallonWorldLauncher.png
StartupWMClass=PhallonWorldLauncher
Categories=Game;
Terminal=false
E
  have update-desktop-database && update-desktop-database "$APPS" 2>/dev/null
  local desk; desk=$(have xdg-user-dir && xdg-user-dir DESKTOP || echo "$HOME/Desktop")
  if [ -d "$desk" ] && [ "$desk" != "$HOME" ]; then
    cp "$APPS/phallonworld.desktop" "$desk/PhallonWorld-Linux.desktop" && chmod +x "$desk/PhallonWorld-Linux.desktop"
    have gio && gio set "$desk/PhallonWorld-Linux.desktop" metadata::trusted true 2>/dev/null
  fi
  ok "Version $VERSION"
}

# ---- Start: what the icon does -----------------------------------------------------------------
tell() { echo "$*"; have notify-send && notify-send -a PhallonWorld -i "$HOME_DIR/launcher/PhallonWorldLauncher.png" PhallonWorld "$*" 2>/dev/null; return 0; }
start() {
  [ -x "$HOME_DIR/launcher/AppRun" ] || stop "PhallonWorld is not installed here. Start the installer without --start."
  local log="$HOME_DIR/launcher.log"
  if ! pgrep -x PhallonWorldLau >/dev/null 2>&1 && read_list 4 && [ "$VERSION" != "$(cat "$HOME_DIR/version" 2>/dev/null)" ]; then
    tell "Updating the launcher. It opens by itself in a moment."
    if get_launcher >"$HOME_DIR/update.log" 2>&1; then exec "$HOME_DIR/setup.sh" --start; fi
    tell "The update did not work, so the launcher you have opens."
  fi
  pgrep -x steam >/dev/null 2>&1 || tell "Open Steam and sign in before you press Play."
  # The launcher finds Steam and the game by itself.
  NW_LAUNCHER_PROTON="$HOME_DIR/proton/proton" env -u LD_PRELOAD "$HOME_DIR/launcher/AppRun" >"$log" 2>&1 ||
    tell "The launcher closed with an error. The reason is in $log"
}

uninstall() {
  step "Remove PhallonWorld"
  echo "  This removes $HOME_DIR (launcher and downloaded Proton) and the icons."
  echo "  It keeps Steam, New World and your launcher settings (${XDG_CONFIG_HOME:-$HOME/.config}/phallonworld-launcher)."
  ask "Remove it?" || { echo "  Nothing was removed."; return; }
  local desk; desk=$(have xdg-user-dir && xdg-user-dir DESKTOP || echo "$HOME/Desktop")
  rm -rf "$HOME_DIR"; rm -f "$APPS/phallonworld.desktop" "$desk/PhallonWorld-Linux.desktop"
  [ ! -L "$BIN/phallonworld" ] || rm -f "$BIN/phallonworld"
  if [ -e /etc/apparmor.d/phallonworld-bwrap ] && ask "Remove the AppArmor rule for bwrap too?"; then
    as_root apparmor_parser -R /etc/apparmor.d/phallonworld-bwrap; as_root rm -f /etc/apparmor.d/phallonworld-bwrap
  fi
  ok "Removed"
}

main() {
  CHECK=0
  case "${1:-}" in
    --start) start; exit ;;
    --uninstall) uninstall; exit ;;
    --check) CHECK=1 ;;
    "") ;;
    *) sed -n '2,5p' "$0"; exit 1 ;;
  esac
  printf '\n%sPhallonWorld for Linux%s\n' "$B" "$N"
  step "1. This PC"; look_at_system
  programs; sandbox; steam_and_game; proton; launcher
  [ "$CHECK" = 0 ] || { printf '\nNothing was changed.\n\n'; exit; }
  step "Done"
  echo "  Open Steam and sign in, then start PhallonWorld from your applications menu or the desktop icon."
  echo "  Do not start the game from Steam: that goes to Amazon's servers."
  echo
}
main "$@"
