# Releases

## Before the first release

The GitHub repository is set in one place: `REPO` in `crates/app-core/src/lib.rs` (`Yato238minus1/iron-sheets`). The in-app updater asks `https://api.github.com/repos/<REPO>/releases/latest`; until the first release exists there, the API answers 404: the daily startup check stays silent, while "Check for updates" shows "no release is published yet" with Retry.

## Cutting a release

1. Set the version in the root `Cargo.toml` (`[workspace.package] version`), commit.
2. Tag that commit with the same version and push the tag:

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

`.github/workflows/release.yml` runs on every pushed `v*` tag. It fails at once when the tag is not `v` + the workspace version: the updater compares the tag with the version compiled into the binary, so a mismatch would offer the same release forever.

## What the workflow produces

Four build jobs (Linux and Windows × `default` features and `full` / `--all-features`), then one release job:

| Asset | Content |
|-|-|
| `iron-sheets-<version>-x86_64-unknown-linux-gnu.tar.gz`, `iron-sheets-full-<version>-x86_64-unknown-linux-gnu.tar.gz` | `iron-sheets`, `assets/` (desktop file, icons), `scripts/install-linux.sh`, `LICENSE`, `THIRD-PARTY-LICENSES.txt` |
| `iron-sheets-<version>-x86_64-pc-windows-msvc.zip`, `iron-sheets-full-<version>-x86_64-pc-windows-msvc.zip` | `iron-sheets.exe`, `LICENSE`, `THIRD-PARTY-LICENSES.txt` |
| `iron-sheets-x86_64-unknown-linux-gnu`, `iron-sheets-full-x86_64-unknown-linux-gnu`, `iron-sheets-x86_64-pc-windows-msvc.exe`, `iron-sheets-full-x86_64-pc-windows-msvc.exe` | the bare executables the in-app updater downloads (each build updates within its own variant) |
| `SHA256SUMS` | `sha256sum` of all of the above; the updater refuses a download that does not match |

The release is created with `gh release create --generate-notes` (notes from the merged pull requests and commits since the previous tag).

Linux is built on `ubuntu-24.04` with `pkg-config libssl-dev libfontconfig1-dev libwayland-dev libxkbcommon-dev` (plus `libgtk-3-dev libwebkit2gtk-4.1-dev` for `full`; the Linux `full` binary dynamically links GTK 3 and WebKitGTK 4.1 at runtime). Windows is built on `windows-latest` with MSVC (`ilammy/msvc-dev-cmd` for `rc.exe` icon embedding); TLS is SChannel there, so no OpenSSL. Packaging is `scripts/package-release.sh <target> [default|full]`, which also works locally after a release build (writes `dist/`).

Installing from the Linux archive: unpack and run `scripts/install-linux.sh` inside it (it picks the `iron-sheets` next to it; `PREFIX` defaults to `~/.local`).

## CI

`.github/workflows/ci.yml` runs on pushes to `main` and on pull requests: Linux runs `cargo test --workspace --locked`, `cargo clippy --workspace --locked -- -D warnings` (default and `--all-features`), `scripts/check-comments.py`, `scripts/third-party-licenses.py --check`, and `scripts/open-work.py --check` (with `libvulkan1` + `mesa-vulkan-drivers` for headless wgpu tests); Windows runs `cargo check --workspace --locked` for default and `--all-features`.

Neither workflow has been run yet.
