# Contribute to giclean

[日本語](CONTRIBUTING.md) | English

## Set up your environment

On macOS or Linux, install Git 2.47 or later, [rustup](https://rustup.rs/), and Python 3 for performance checks. No external crates or Python packages are required.

Development, CI, and releases use [rust-toolchain.toml](rust-toolchain.toml). `Cargo.toml` sets the minimum Rust version to 1.89. Check `rustup show active-toolchain` because `RUSTUP_TOOLCHAIN` and directory overrides take precedence.

## Run and build

```sh
rustup toolchain install
cargo run -- br --dry-run
make fmt    # Format the code
make check  # Check formatting, run Clippy, and run tests
make build  # Build target/release/giclean
```

`make install` runs `cargo install --path . --locked` and installs in Cargo's binary directory, usually `~/.cargo/bin`.

### Compare elapsed times

CI compares release builds on the same runner per platform. Use the PR base, previous push head, or new branch's parent as the baseline. Skip root commits.

Each case uses two warmups per binary and 12 pairs in alternating order. If the median increases by more than both 30% and 30 ms, CI measures 12 more pairs. The median across all 24 pairs must exceed both thresholds to fail.

```sh
python3 scripts/check_performance.py --baseline /path/to/before/giclean --candidate target/release/giclean
```

Check the CI logs, job summary, or `performance-results.json`. Timing excludes setup, restoration, and verification. Tests exclude real networks, SSH, and `wt`. The [manual targets](docs/performance.en.md) are under 2 seconds on first connection and under 1 second on reuse.

## Verify changes

1. Add [integration tests](tests/) for behavior changes. Check the [performance script](scripts/check_performance.py) for benchmark cases.
2. Run `make check` for formatting, Clippy with warnings as errors, all Rust test targets, and Python unit tests.
3. Run `make build` for a locked release build.
4. Verify remote CI results before reporting success.

Limit deletion tests to temporary repositories with a bare `origin`. Isolate global Git settings. Avoid real sessions and external networks. Use a test `gh` for GitHub calls and local `upload-pack` for SSH.

## Release and document changes

The project has no distribution license. Keep `publish = false` and avoid publishing to crates.io.

In `Cargo.toml`, bump `package.version` by patch for fixes, minor for additions, or major for breaking changes. The build embeds this value in `giclean --version`.

1. Update `Cargo.toml`.
2. Run `cargo check` to update `Cargo.lock`.
3. Run `make check` and `make build`. Merge the changes into `main`.
4. At the release commit on `main`, create an annotated tag. Replace `X.Y.Z` with the release version and push only that tag.

   ```sh
   git tag -a vX.Y.Z -m "giclean vX.Y.Z"
   git push origin vX.Y.Z
   ```

5. Check the **Release** workflow and the published files on [GitHub Releases](https://github.com/kosnu/giclean/releases).

The workflow checks the tag against `Cargo.toml`. It runs `make check` and `make build` on x86_64 and aarch64 for macOS and Linux. Once all builds pass, it publishes versioned target archives in `.tar.gz` format, `SHA256SUMS`, and generated release notes. Linux builds use Ubuntu 24.04 and require glibc 2.39 or later.

Versions such as `0.2.0-rc.1` with tag `v0.2.0-rc.1` produce GitHub prereleases. Never move or reuse a published tag. Release fixes under a new version.

Keep the [README](README.en.md) to an overview, installation, basic usage, and links. Document behavior and limits in [br](docs/commands/br.en.md) and [wt](docs/commands/wt.en.md). Explain design decisions and SSH connections in [Design](docs/design.en.md).

## Keep Japanese and English in sync

1. Update `name.md` and `name.en.md` together in the same directory.
2. Link to the translation at the top. Keep body links in the same language. Preserve existing paths and headings.
3. Compare examples, requirements, deletion rules, protections, and `--dry-run`. Verify that both pages rule out automatic fetches.
4. Preview both pages and follow each link.
