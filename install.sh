#!/usr/bin/env bash
# Mechwright Studio installer for macOS and Linux.
#
# Installs what is needed to build the program (Rust, a C compiler and, on
# Linux, the windowing libraries), builds it, and installs it for the current
# user. It asks for your password only if system packages are missing.
#
# Run it from the project folder:
#     ./install.sh
#
# Options:
#     --uninstall     remove the installed program

set -euo pipefail

SOURCE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
SHARE_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
DESKTOP_FILE="${SHARE_DIR}/applications/mechwright.desktop"

step() { printf '\n==> %s\n' "$1"; }
have() { command -v "$1" >/dev/null 2>&1; }

if [ "${1:-}" = "--uninstall" ]; then
    step "Removing Mechwright Studio"
    rm -f "${BIN_DIR}/mechwright" "${DESKTOP_FILE}"
    rm -rf "${SHARE_DIR}/mechwright"
    echo "Your projects and settings were not touched."
    exit 0
fi

if [ ! -f "${SOURCE}/Cargo.toml" ]; then
    echo "Run this script from the Mechwright project folder." >&2
    exit 1
fi

OS="$(uname -s)"

# ---- 1. System packages -----------------------------------------------------
step "Checking system packages"
if [ "${OS}" = "Darwin" ]; then
    if ! xcode-select -p >/dev/null 2>&1; then
        echo "Installing the Xcode command line tools. Follow the window that opens,"
        echo "then run this script again."
        xcode-select --install || true
        exit 1
    fi
    echo "found: Xcode command line tools"
elif [ "${OS}" = "Linux" ]; then
    if have apt-get; then
        sudo apt-get update
        sudo apt-get install -y build-essential pkg-config curl \
            libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libxcb1-dev \
            libfontconfig1-dev libgtk-3-dev libvulkan1 mesa-vulkan-drivers
    elif have dnf; then
        sudo dnf install -y gcc gcc-c++ make pkgconf-pkg-config curl \
            libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel \
            fontconfig-devel gtk3-devel vulkan-loader mesa-vulkan-drivers
    elif have pacman; then
        sudo pacman -S --needed --noconfirm base-devel pkgconf curl \
            libxkbcommon libxkbcommon-x11 wayland libx11 libxcb fontconfig gtk3 vulkan-icd-loader
    elif have zypper; then
        sudo zypper install -y gcc gcc-c++ make pkg-config curl \
            libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel \
            fontconfig-devel gtk3-devel libvulkan1
    else
        echo "Unknown package manager. Install a C compiler, pkg-config and the development"
        echo "packages for xkbcommon, wayland, X11, fontconfig and GTK 3, then run this again."
    fi
else
    echo "Unsupported system: ${OS}. On Windows use install.bat." >&2
    exit 1
fi

# ---- 2. Rust ----------------------------------------------------------------
step "Checking for Rust"
if [ -f "${HOME}/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "${HOME}/.cargo/env"
fi
if have cargo; then
    echo "found: $(cargo --version)"
else
    echo "Installing Rust with rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    # shellcheck disable=SC1091
    . "${HOME}/.cargo/env"
fi

# ---- 3. Build ---------------------------------------------------------------
step "Building Mechwright Studio (the first build takes several minutes)"
(cd "${SOURCE}" && cargo build --release -p mechwright)

# ---- 4. Install -------------------------------------------------------------
step "Installing to ${BIN_DIR}"
mkdir -p "${BIN_DIR}" "${SHARE_DIR}/mechwright/docs" "${SHARE_DIR}/mechwright/samples"
install -m 755 "${SOURCE}/target/release/mechwright" "${BIN_DIR}/mechwright"
cp "${SOURCE}/LICENSE" "${SOURCE}/README.md" "${SHARE_DIR}/mechwright/"
cp "${SOURCE}"/docs/*.md "${SHARE_DIR}/mechwright/docs/"
cp "${SOURCE}"/samples/* "${SHARE_DIR}/mechwright/samples/"

if [ "${OS}" = "Linux" ]; then
    mkdir -p "$(dirname "${DESKTOP_FILE}")"
    cat > "${DESKTOP_FILE}" <<EOF
[Desktop Entry]
Type=Application
Name=Mechwright Studio
Comment=Engineering design for 3D printing
Exec=${BIN_DIR}/mechwright %f
Terminal=false
Categories=Graphics;Engineering;3DGraphics;
EOF
    echo "created ${DESKTOP_FILE}"
fi

step "Done"
echo "Mechwright Studio $("${BIN_DIR}/mechwright" --version) is installed."
case ":${PATH}:" in
    *":${BIN_DIR}:"*) echo "Start it with:  mechwright" ;;
    *) echo "Start it with:  ${BIN_DIR}/mechwright"
       echo "(add ${BIN_DIR} to your PATH to run it as just 'mechwright')" ;;
esac
echo "Try the sample:  mechwright ${SHARE_DIR}/mechwright/samples/demo.gpb"
