#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${1:-../public/cli}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
version=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' Cargo.toml)
test -n "$version"
sed "s/@version@/$version/g" install.cmd.in > "$stage/template"
for os in linux darwin windows; do
    for arch in amd64 arm64; do
        file="$out/farlook-$os-$arch"
        if [ "$os" = windows ]; then file="$file.exe"; fi
        test -s "$file"
        if command -v sha256sum >/dev/null; then
            sum=$(sha256sum "$file")
        else
            sum=$(shasum -a 256 "$file")
        fi
        sed "s/@${os}_${arch}@/${sum%% *}/g" "$stage/template" > "$stage/next"
        mv "$stage/next" "$stage/template"
    done
done
mkdir "$stage/fl-setup"
mv "$stage/template" "$stage/fl-setup/run.cmd"
chmod 755 "$stage/fl-setup/run.cmd"
tar -cf "$out/install.tar" -C "$stage" fl-setup/run.cmd
