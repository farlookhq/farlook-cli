# Farlook CLI

Search the web, extract pages, crawl sites and manage monitors from the terminal using the [Farlook API](https://farlook.dev/docs/cli).

## Install or update

Run in Bash or Zsh on Linux and macOS, or Command Prompt on Windows 10/11:

```sh
mkdir fl-setup && curl -fsSL https://github.com/farlookhq/farlook-cli/releases/latest/download/install.tar | tar -xf - && "./fl-setup/run.cmd"
```

The installer downloads the matching x64 or ARM64 executable from the same release and checks its SHA-256 before installation. Restart your terminal if prompted. [Manual downloads and checksums](https://github.com/farlookhq/farlook-cli/releases/latest).

## Quick start

Create a [workspace API key](https://farlook.dev/dashboard/keys) with the scopes you need. In Bash:

```bash
read -rs -p 'Farlook API key: ' FARLOOK_API_KEY
export FARLOOK_API_KEY
farlook usage
farlook search 'PostgreSQL indexing' --limit 5
farlook extract https://www.postgresql.org/about/ --format text
farlook --help
```

In PowerShell 7+, set `$env:FARLOOK_API_KEY = Read-Host 'Farlook API key' -MaskInput`. Keep keys out of scripts, logs and issues. `usage` is free; other commands may spend workspace credits.

## Development

```sh
cargo test --locked --manifest-path cli/Cargo.toml
```

## Distribution

The Dockerfile builds Linux, Windows and macOS binaries for amd64 and arm64. `cli/build.sh` embeds the six SHA-256 hashes in `install.tar`. For a local build:

```sh
docker build --target cli_amd64 -t farlook-cli .
mkdir -p public/cli
id=$(docker create farlook-cli)
docker cp "$id:/dist/." public/cli/
docker rm "$id"
cargo test --locked --manifest-path cli/Cargo.toml -- --include-ignored
```

The installer test uses a temporary home and a local download server. On Windows run it only on disposable CI runners because the installer updates the user PATH.

For a release, update the version in `cli/Cargo.toml` and `cli/Cargo.lock`, then push the matching `vX.Y.Z` tag. CI tests installation on all six platforms before publishing the executables, installer and `SHA256SUMS`.
