# Farlook CLI

Search the web, extract pages, crawl sites and manage monitors from the terminal using the [Farlook API](https://farlook.dev/docs/cli).

## Install or update

Linux and macOS:

```sh
curl -fsSL https://farlook.dev/install | bash
```

Windows (PowerShell):

```powershell
irm https://farlook.dev/install.ps1 | iex
```

The installer downloads the matching x64 or ARM64 executable and checks its SHA-256 before installation. Restart your terminal if prompted. [Manual downloads and checksums](https://github.com/farlookhq/cli/releases/latest).

## Quick start

Create a [workspace API key](https://farlook.dev/dashboard/keys) with the scopes you need. Paste it at the hidden prompt:

```bash
farlook login
farlook status
farlook search 'PostgreSQL indexing' --limit 5
farlook extract https://www.postgresql.org/about/ --format text
farlook --help
```

The first interactive API command also prompts for a missing key. Login verifies the key before storing it in plain text at `~/.farlook/api-key` (0600 on Unix). `farlook logout` deletes the local copy. Revoke keys in the dashboard. `farlook status --json` lists permissions and shows credits only with the `usage` scope. Login and status are free.

In automation, set `FARLOOK_API_KEY` through your secret store. It takes precedence over a saved key and is required for custom API origins. Non-interactive commands never prompt.

## Read archived pages

Use a workspace key with the `extract` scope. Dates are cutoffs at 00:00 UTC.
Check the capture timestamps in the response. Farlook never substitutes live content.

```sh
farlook rewind https://www.php.net/ --timeline
farlook rewind https://www.php.net/ --as-of 2026-12-01 --compare-as-of 2026-12-24
farlook contents https://www.php.net/ https://www.python.org/ --as-of 2026-12-24
farlook extract https://www.php.net/ --snapshot-as-of 2026-12-24 --summary --semantic --query "security fixes"
```

`--as-of` aliases `--snapshot-as-of`. Contents accepts 1 to 10 URLs. Check `statuses`
for missing captures. Use `--no-text` to omit Markdown or `rewind --html` for raw HTML.
A timeline or page costs one credit, a diff costs two. AI summaries and semantic
highlights together add one credit per page if delivered. `--highlights` uses keyword
matches at no extra cost. See the [Rewind reference](https://farlook.dev/docs/rewind).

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
