# Commands of the rpi fork. The order is: check, clippy, tests, then a full build.
# Any warning is an error: see [build] in .cargo/config.toml.

set shell := ["bash", "-euo", "pipefail", "-c"]

# clippy and rustfmt come from the flake, in the pinned version.
dev := if env("IN_NIX_SHELL", "") == "" { "nix develop -c" } else { "" }
crates := "-p pi_agent_rust -p pi_ui -p pi_cli"
# The features of the nix package. The default ones are always on.
nix_features := "clipboard,image-resize"

# Only the changed crate compiles again after an edit.
export CARGO_PROFILE_TEST_INCREMENTAL := "true"

_default:
    @just --list --unsorted

# Fast check while you edit the terminal front-end.
ui:
    {{ dev }} cargo check --locked -p pi_ui --lib

# Check all the code, tests included.
check:
    {{ dev }} cargo check --locked {{ crates }} --all-targets

# Check the program with the features of the nix package.
check-nix:
    {{ dev }} cargo check --locked -p pi_cli --bin pi --features {{ nix_features }}

# The clippy run of the CI.
clippy:
    {{ dev }} cargo clippy --locked {{ crates }} --all-targets --keep-going --features internal-legacy-capture -- -D warnings

# Format the terminal front-end. Upstream does not format all core files with this
# version, and to format them here would conflict with every merge.
fmt:
    {{ dev }} cargo fmt -p pi_ui

# Fail when a file of the front-end is not formatted.
fmt-check:
    {{ dev }} cargo fmt -p pi_ui --check

# Everything that finds a problem without a run. clippy reports all that `check` does.
lint: fmt-check clippy check-nix

# Unit tests of the terminal front-end, for example `just test-ui interactive_ftui::settings`.
test-ui *filter: (_test "-p pi_ui --lib" filter)

# Unit tests of the core. Give a filter: all of them take very long.
test-core +filter: (_test "-p pi_agent_rust --lib" filter)

# One test file that starts the program, for example `just test-cli e2e_cli`.
test-cli file *filter: (_test "-p pi_cli --test " + file filter)

# Tests never see the real config folder.
_test args filter:
    home=$(mktemp -d); trap 'rm -rf "$home"' EXIT; \
    PI_CODING_AGENT_DIR="$home" {{ dev }} cargo test --locked {{ args }} -- {{ filter }}

# Build rpi with nix, only after a clean lint.
build: lint
    nix build .#rpi --out-link target/rpi -L
    target/rpi/bin/rpi --version

# Run before a push.
ready: lint test-ui build
