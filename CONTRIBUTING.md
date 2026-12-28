# Contributing to iron sheets

This project is primarily built around my own workflow, so I maintain it mostly solo. That said, issues and pull requests are welcome and I will review them as time allows. If you submit a PR, please keep code quality high, follow the repository conventions, and ensure your changes preserve accessibility.

## Prerequisites

- Rust 1.95+ (see `rust-version` in [Cargo.toml](Cargo.toml))
- On Linux: `lld` (rustc's default) or `mold` for release builds
- Architecture, performance, portability, and style rules are documented in [AGENTS.md](AGENTS.md)

## Useful commands

```sh
cargo run -p iron-sheets                                                            # dev build
cargo test --workspace                                                              # all tests
cargo test -p iron-sheets --test it                                                 # UI tests (screenshots in target/ui-shots/)
cargo fmt --all --check                                                             # formatting check (enforced by CI)
cargo clippy --workspace --all-targets -- -D warnings                               # lint (default features)
cargo clippy --workspace --all-targets --all-features -- -D warnings                # lint (all features)
python3 scripts/check-comments.py                                                   # comment baseline check
python3 scripts/third-party-licenses.py --check                                     # license notice check
scripts/check-features.sh [feature...]                                              # check optional cargo features individually
cargo check -p iron-sheets --target x86_64-pc-windows-msvc                          # Windows type-check (see AGENTS.md for Linux cross-check)
```

Perf tests run at release speed with the `perf` profile. Build once, then run the test binary directly so repeated runs skip cargo:

```sh
cargo test -p iron-sheets --profile perf --test perf --no-run   # prints "Executable tests/perf.rs (<path>)"
cd crates/app && <path> general:: --nocapture --test-threads 1
```

Performance numbers from changes on the frame or keystroke path go in [docs/features.md](docs/features.md).
