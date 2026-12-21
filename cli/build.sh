#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:-../public/cli}
mkdir -p "$out"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target}
export CC_x86_64_unknown_linux_musl=clang
export CC_aarch64_unknown_linux_musl=clang
export AR_x86_64_unknown_linux_musl=llvm-ar
export AR_aarch64_unknown_linux_musl=llvm-ar
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export CC_aarch64_pc_windows_gnullvm=aarch64-w64-mingw32-clang
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=$CC_x86_64_pc_windows_gnullvm
export CARGO_TARGET_AARCH64_PC_WINDOWS_GNULLVM_LINKER=$CC_aarch64_pc_windows_gnullvm
cargo build --locked --release \
    --target x86_64-unknown-linux-musl --target aarch64-unknown-linux-musl \
    --target x86_64-pc-windows-gnullvm --target aarch64-pc-windows-gnullvm
cargo zigbuild --locked --release --target x86_64-apple-darwin --target aarch64-apple-darwin
for os in linux darwin windows; do
    case "$os" in
        linux) platform=unknown-linux-musl ;;
        darwin) platform=apple-darwin ;;
        windows) platform=pc-windows-gnullvm ;;
    esac
    for arch in amd64 arm64; do
        cpu=x86_64
        if [ "$arch" = arm64 ]; then cpu=aarch64; fi
        name="farlook-$os-$arch"
        ext=
        if [ "$os" = windows ]; then ext=.exe; name="$name$ext"; fi
        cp "$CARGO_TARGET_DIR/$cpu-$platform/release/farlook$ext" "$out/$name"
    done
done
sh package.sh "$out"
