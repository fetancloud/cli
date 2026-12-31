set positional-arguments

default:
    @just --list

run *args:
    @cargo run --quiet -- "$@"

fmt:
    cargo fmt

test *args:
    cargo test --locked "$@"

check:
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked

build:
    cargo build --release --locked
    @ls -lh target/release/fetan

install:
    cargo install --path . --locked
