#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "=== ThinkPro Vantage Upgrade ==="
echo ""

cleanup_local_shadow() {
    local local_bin="$HOME/.local/bin/thinkpro-vantage"
    local local_desktop="$HOME/.local/share/applications/thinkpro-vantage.desktop"

    if [ -x /usr/bin/thinkpro-vantage ] && [ -e "$local_bin" ]; then
        echo "Removing stale local binary shadow ($local_bin) so /usr/bin/thinkpro-vantage is used..."
        rm -f "$local_bin"
    fi

    if [ -f "$local_desktop" ] && grep -q "$HOME/.local/bin/thinkpro-vantage" "$local_desktop" 2>/dev/null; then
        echo "Removing stale user desktop entry ($local_desktop)..."
        rm -f "$local_desktop"
    fi
}

if command -v pacman >/dev/null 2>&1 && command -v makepkg >/dev/null 2>&1; then
    VERSION=$(grep -oE '"version": *"[^"]+"' package.json | head -n 1 | sed -E 's/.*"([^"]+)"/\1/')
    TMP_BUILD_DIR="$(mktemp -d)"
    trap 'rm -rf "$TMP_BUILD_DIR"' EXIT

    echo "Arch-family system detected. Building v${VERSION} package with makepkg..."
    cp packaging/aur/PKGBUILD "$TMP_BUILD_DIR/PKGBUILD"
    sed -i -E "s/^pkgver=.*/pkgver=${VERSION}/" "$TMP_BUILD_DIR/PKGBUILD"

    # Package the local checkout into the tarball PKGBUILD expects so local
    # fixes or checked-out tags build deterministically without extra clones.
    tar \
        --exclude='.git' \
        --exclude='src-tauri/target' \
        --exclude='node_modules' \
        --exclude='docs/.vitepress/cache' \
        --exclude='docs/.vitepress/dist' \
        --transform "s,^\.,thinkpro-vantage-${VERSION}," \
        -czf "$TMP_BUILD_DIR/thinkpro-vantage-${VERSION}.tar.gz" .

    (
        cd "$TMP_BUILD_DIR"
        makepkg -f --noconfirm
    )

    PKG_FILE=$(ls -t "$TMP_BUILD_DIR"/thinkpro-vantage-*.pkg.tar.* 2>/dev/null | grep -v -- '-debug-' | head -n 1 || true)
    if [ -z "$PKG_FILE" ]; then
        echo "Error: makepkg did not produce a package archive."
        exit 1
    fi

    echo "Installing $(basename "$PKG_FILE")..."
    sudo pacman -U --noconfirm "$PKG_FILE"
    cleanup_local_shadow
elif command -v dpkg >/dev/null 2>&1; then
    # Build the .deb only. A bare `tauri build` also bundles an AppImage, and that
    # step shells out to linuxdeploy, whose failure aborts this script with `set -e`
    # before the .deb it already produced is ever installed. Nothing here uses the
    # AppImage, and skipping it also cuts the build time noticeably.
    echo "Building .deb package..."
    npm run tauri build -- --bundles deb

    DEB=$(ls -t src-tauri/target/release/bundle/deb/*.deb 2>/dev/null | head -n 1 || true)
    if [ -z "$DEB" ]; then
        echo "Error: No .deb package found"
        exit 1
    fi

    VERSION=$(basename "$DEB" | grep -oP '\d+\.\d+\.\d+')
    echo "Installing ThinkPro Vantage v${VERSION}..."
    sudo dpkg -i "$DEB"
    cleanup_local_shadow
elif command -v rpm >/dev/null 2>&1; then
    echo "Building .rpm package..."
    npm run tauri build -- --bundles rpm

    RPM=$(ls -t src-tauri/target/release/bundle/rpm/*.rpm 2>/dev/null | head -n 1 || true)
    if [ -z "$RPM" ]; then
        echo "Error: No .rpm package found"
        exit 1
    fi

    VERSION=$(basename "$RPM" | grep -oP '\d+\.\d+\.\d+')
    echo "Installing ThinkPro Vantage v${VERSION}..."
    if command -v dnf >/dev/null 2>&1; then
        sudo dnf install -y "$RPM"
    else
        sudo rpm -Uvh --replacepkgs "$RPM"
    fi
    cleanup_local_shadow
else
    echo "Unsupported package manager. Install a release bundle (.AppImage/.deb/.rpm) from:"
    echo "  https://github.com/ArkhiMuttaqina/thinkpro-vantage/releases/latest"
    exit 1
fi

echo ""
echo "✓ ThinkPro Vantage v${VERSION} installed successfully!"
echo "  Restart the app to use the new version."
