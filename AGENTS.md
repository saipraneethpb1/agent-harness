# Repository Instructions

## Git & Commit Policy
- Never add AI trailers, attribution lines, or `Co-Authored-By` lines to commit messages.
- Only the repository owner is the contributor.
- Write clean, concise, imperative commit messages.

## Build & Verification
- Format check: `cargo fmt --check`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Tests: `cargo test`
- Release build: `cargo build --release`
- Local install: `cargo install --path .` or `./install.sh`
