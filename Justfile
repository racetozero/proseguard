default:
    @just --list

# Format all tracked files through prek.
fmt:
    @prek run --all-files

# Run the Rust checks and tests.
test:
    @cargo clippy --workspace --all-targets -- -D warnings
    @cargo nextest run --workspace
    @cargo test --workspace --doc

# Make real commits through the prek and pre-commit hooks.
hook-test:
    @tests/hooks.sh

# Measure the engine and the command.
bench:
    @cargo build --release
    @uv run scripts/benchmark.py target/release/proseguard
    @cargo nextest run -p proseguard-core --release --run-ignored only --no-capture -E 'test(~benchmark_performance_)'

# Compare the MiniLM scorer with the original. PATH is the Slop Sans file neural.js.
minilm-test path:
    @PROSEGUARD_MINILM="$(realpath "{{ path }}")" cargo nextest run --release -p proseguard-core --run-ignored only minilm

# Compare the rules and data with the newest upstream commit.
upstream-check:
    @scripts/slopsans-upstream.sh check

# Copy the newest upstream data and record the results of the real font.
upstream-sync:
    @scripts/slopsans-upstream.sh sync

# Run every release gate and build one native archive without publishing.
release-check version target="":
    @scripts/release.sh check "{{ version }}" "{{ target }}"

# Check, confirm, tag, and publish a release from a clean main branch.
release version target="":
    @scripts/release.sh release "{{ version }}" "{{ target }}"
