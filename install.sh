#!/usr/bin/env bash
# Mechwright Studio installer for macOS and Linux. Paste into a terminal:
#
#     curl -fsSL https://raw.githubusercontent.com/GeekatplayStudio/Mechwright/main/install.sh | bash
#
# It fetches the ready program for this computer and installs it for the
# current user. When there is none that runs here, or with --build, it builds
# the program instead: then it also installs Rust, a C compiler and, on Linux,
# the libraries for windows. A password is asked for only when packages of the
# system are missing.
#
# Options (from the project folder: ./install.sh --build):
#     --build         build it, do not fetch the ready program
#     --uninstall     remove the program

set -euo pipefail

REPO="GeekatplayStudio/Mechwright"
BIN_DIR="${HOME}/.local/bin"
SHARE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
DESKTOP_FILE="${SHARE_DIR}/applications/mechwright.desktop"
ICON_FILE="${SHARE_DIR}/icons/hicolor/256x256/apps/mechwright.png"
MAC_APP="${HOME}/Applications/Mechwright Studio.app"
WORK=""

# In a container one often is the administrator, and there is no sudo.
if [ "$(id -u)" = 0 ] && ! command -v sudo >/dev/null 2>&1; then sudo() { "$@"; }; fi

step() { printf '\n==> %s\n' "$1"; }
have() { command -v "$1" >/dev/null 2>&1; }
fail() {
    printf '\nIt did not work: %s\n' "$1" >&2
    echo "Help: https://github.com/${REPO}/issues" >&2
    exit 1
}
clean() { if [ -n "${WORK}" ]; then rm -rf "${WORK}"; fi; }
trap clean EXIT

remove() {
    step "Removing Mechwright Studio"
    rm -f "${BIN_DIR}/mechwright" "${BIN_DIR}/mechwright.old" "${DESKTOP_FILE}" "${ICON_FILE}"
    rm -rf "${SHARE_DIR}/mechwright" "${MAC_APP}"
    echo "Your projects and settings were not touched."
}

# Packages the program needs to run; for building, those to compile with too.
packages() {
    local build="$1"
    if have apt-get; then
        local list="curl libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libx11-6 libxcb1 libfontconfig1 libvulkan1 mesa-vulkan-drivers"
        [ "${build}" = yes ] && list="${list} build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libxcb1-dev libfontconfig1-dev"
        sudo apt-get update
        # shellcheck disable=SC2086
        sudo apt-get install -y ${list}
    elif have dnf; then
        local list="curl libxkbcommon libxkbcommon-x11 libwayland-client libX11 libxcb fontconfig vulkan-loader mesa-vulkan-drivers"
        [ "${build}" = yes ] && list="${list} gcc gcc-c++ make pkgconf-pkg-config libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel fontconfig-devel"
        # shellcheck disable=SC2086
        sudo dnf install -y ${list}
    elif have pacman; then
        local list="curl libxkbcommon libxkbcommon-x11 wayland libx11 libxcb fontconfig vulkan-icd-loader"
        [ "${build}" = yes ] && list="${list} base-devel pkgconf"
        # shellcheck disable=SC2086
        sudo pacman -S --needed --noconfirm ${list}
    elif have zypper; then
        local list="curl libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libX11-6 libxcb1 fontconfig libvulkan1"
        [ "${build}" = yes ] && list="${list} gcc gcc-c++ make pkg-config libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel fontconfig-devel"
        # shellcheck disable=SC2086
        sudo zypper install -y ${list}
    else
        echo "This system's package manager is not known here. If the program does not start,"
        echo "install xkbcommon, wayland, X11, fontconfig and the Vulkan loader by hand."
    fi
}

lacks_libraries() {
    have ldconfig || [ -x /sbin/ldconfig ] || return 1
    local known lib
    known="$( (ldconfig -p 2>/dev/null || /sbin/ldconfig -p) )"
    for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libfontconfig.so.1 libvulkan.so.1; do
        case "${known}" in *"${lib}"*) ;; *) return 0 ;; esac
    done
    return 1
}

# Fetch the ready program to ${WORK}/mechwright. Fails when there is none, or
# when it does not run here, as on a system older than the one it was made on.
fetch() {
    local system chip
    case "${OS}" in Darwin) system=macos ;; *) system=linux ;; esac
    case "$(uname -m)" in x86_64 | amd64) chip=x64 ;; arm64 | aarch64) chip=arm64 ;; *) return 1 ;; esac
    step "Getting Mechwright Studio"
    curl -fL --progress-bar -o "${WORK}/mechwright" "https://github.com/${REPO}/releases/latest/download/mechwright-${system}-${chip}" || return 1
    chmod 755 "${WORK}/mechwright"
    if [ "${OS}" = Linux ] && lacks_libraries; then
        step "Installing libraries for windows and graphics"
        packages no
    fi
    "${WORK}/mechwright" --version >/dev/null 2>&1
}

build() {
    step "Step 1 of 3: compiler and libraries"
    if [ "${OS}" = Darwin ]; then
        if ! xcode-select -p >/dev/null 2>&1; then
            xcode-select --install || true
            fail "Apple's command line tools are missing. Press Install in the window that opened, wait until it is done, then do the same step again."
        fi
        echo "found: Xcode command line tools"
    else
        packages yes
    fi

    step "Step 2 of 3: Rust"
    # shellcheck disable=SC1091
    if [ -f "${HOME}/.cargo/env" ]; then . "${HOME}/.cargo/env"; fi
    if have cargo; then
        echo "found: $(cargo --version)"
    else
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y || fail "Rust could not be fetched. Is this computer online?"
        # shellcheck disable=SC1091
        . "${HOME}/.cargo/env"
    fi

    step "Step 3 of 3: building the program. This takes a while"
    if [ -z "${SOURCE}" ]; then
        mkdir -p "${WORK}/source"
        curl -fsSL "https://github.com/${REPO}/archive/refs/heads/main.tar.gz" | tar -xz -C "${WORK}/source" --strip-components=1 || fail "the source could not be fetched. Is this computer online?"
        SOURCE="${WORK}/source"
    fi
    (cd "${SOURCE}" && cargo build --release -p mechwright) || fail "the build failed. The messages above say why."
    cp "${SOURCE}/target/release/mechwright" "${WORK}/mechwright"
}

# The picture of the program, from the folder or from the net. It is not
# worth stopping for.
icon() {
    if [ -n "${SOURCE}" ]; then
        cp "${SOURCE}/crates/app/assets/icon/mechwright.png" "$1"
    else
        curl -fsSL -o "$1" "https://raw.githubusercontent.com/${REPO}/main/crates/app/assets/icon/mechwright.png"
    fi
}

place_mac() {
    local inside="${MAC_APP}/Contents"
    mkdir -p "${inside}/MacOS" "${inside}/Resources"
    # Written anew, not over the old one: macOS stops a program whose file
    # has been changed in place.
    rm -f "${inside}/MacOS/mechwright"
    install -m 755 "${WORK}/mechwright" "${inside}/MacOS/mechwright"
    if icon "${WORK}/icon.png"; then
        sips -s format icns "${WORK}/icon.png" --out "${inside}/Resources/mechwright.icns" >/dev/null 2>&1 || true
    fi
    cat > "${inside}/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Mechwright Studio</string>
<key>CFBundleIdentifier</key><string>com.geekatplay.mechwright</string>
<key>CFBundleExecutable</key><string>mechwright</string>
<key>CFBundleIconFile</key><string>mechwright</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
    mkdir -p "${BIN_DIR}"
    ln -sf "${inside}/MacOS/mechwright" "${BIN_DIR}/mechwright"
    step "Done"
    echo "Mechwright Studio is in Applications in your home folder. Press Command and Space,"
    echo "type Mechwright and press Enter to start it."
}

place_linux() {
    mkdir -p "${BIN_DIR}" "$(dirname "${DESKTOP_FILE}")" "$(dirname "${ICON_FILE}")"
    # Installed under another name first: a running program cannot be
    # written over, but its name can be given to the new one.
    install -m 755 "${WORK}/mechwright" "${BIN_DIR}/mechwright.new"
    mv -f "${BIN_DIR}/mechwright.new" "${BIN_DIR}/mechwright"
    icon "${ICON_FILE}" || true
    cat > "${DESKTOP_FILE}" <<EOF
[Desktop Entry]
Type=Application
Name=Mechwright Studio
Comment=Engineering design for 3D printing
Exec="${BIN_DIR}/mechwright" %f
Icon=${ICON_FILE}
Terminal=false
StartupWMClass=mechwright
Categories=Graphics;Engineering;3DGraphics;
EOF
    if have update-desktop-database; then update-desktop-database "$(dirname "${DESKTOP_FILE}")" >/dev/null 2>&1 || true; fi
    step "Done"
    echo "Open the list of your applications and type Mechwright to start it."
}

# All in one function, called on the last line: a script that arrived only in
# part does nothing at all.
main() {
    local only_build=no here
    for arg in "$@"; do
        case "${arg}" in
            --uninstall) remove; exit 0 ;;
            --build) only_build=yes ;;
            *) fail "'${arg}' is not known here; there are --build and --uninstall." ;;
        esac
    done
    OS="$(uname -s)"
    case "${OS}" in
        Darwin | Linux) ;;
        *) fail "this script is for macOS and Linux. On Windows use Mechwright-Setup.exe." ;;
    esac
    have curl || { [ "${OS}" = Linux ] && packages no; }
    # The project folder, when it is run from there and not from a pipe.
    SOURCE=""
    if [ -f "${BASH_SOURCE[0]:-}" ]; then
        here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
        if [ -f "${here}/crates/app/Cargo.toml" ]; then SOURCE="${here}"; fi
    fi
    WORK="$(mktemp -d)"
    if [ "${only_build}" = yes ] || ! fetch; then
        if [ "${only_build}" = no ]; then
            echo "There is no ready program for this computer. It will be built here instead."
        fi
        build
    fi
    if [ "${OS}" = Darwin ]; then place_mac; else place_linux; fi
}

main "$@"
