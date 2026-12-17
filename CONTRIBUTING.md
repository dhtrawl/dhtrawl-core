# Contributing to bitmagnet-rs

English | [简体中文](./CONTRIBUTING.zh-CN.md)

Thanks for your interest in contributing to `bitmagnet-rs`! This project is developed with Vibe Coding (AI-assisted implementation with human review, testing, and releases). All contributions are reviewed and validated against the repository tests and benchmarks.

## Before You Start

- Read [README.md](./README.md) and the documentation in [`docs/`](./docs/index.md).
- Open an issue or discussion for larger changes so the approach can be aligned before implementation.
- Keep changes focused: avoid unrelated refactors in the same pull request.

## Required Checks (All PRs)

Before committing and opening a pull request, run:

```bash
cargo test --lib
cargo test
cargo build --release --bins
```

All tests and builds must pass. If you change a build script, dependency set, migration, or feature-gated code, make sure `cargo build --release --bins` builds both `bitmagnet` and `bitmagnet-bench`.

## Performance Testing Is Mandatory

**Any change that may affect crawler or protocol behavior must include real benchmark results.** Do not submit crawler/performance changes based only on unit tests or intuition.

### Standard short benchmark

Run the documented standard command on the designated benchmark host (`<bench-host>`):

```bash
bitmagnet-bench crawl \
  --duration-secs 120 \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

- A short run is only considered stable when it passes **twice consecutively** (both runs meet the expected result).
- Record and report the measured numbers for each run.

### 30-minute validation for optimization changes

For optimization changes, also run the 30-minute validation with the same configuration:

```bash
bitmagnet-bench crawl \
  --duration-secs 1800 \
  --scaling-factor 10 \
  --report-interval-secs 30 \
  --json
```

Include a clear **before vs after** comparison at 120s and 30 minutes. A 30-minute run must not fall below the current 30-minute baseline (currently **22.12 torrents/s** average; see [docs/benchmark.md](./docs/benchmark.md) for the latest recorded baseline). If it is below the current baseline, the optimization must be reverted.

### PR description requirements

Paste real measured numbers in the PR description, including at least:

- torrents/s (and totals / unique counts)
- CPU and RSS
- `ktable_nodes`
- `sample_ok`, `sample_hashes_new`, `sample_hashes_ignored`
- `get_peers_ok`, `metadata_success`
- before/after comparison for optimization changes

Do not fabricate, estimate, or extrapolate benchmark results. Unverified results must be marked as pending validation. A single run must not be described as stable.

### Where benchmarks may run

- Run performance tests **only on `<bench-host>`**.
- Build artifacts on `<build-host>`, then copy the bench binary to `<bench-host>:/tmp/bitmagnet-benchN` (use a new numbered binary name).
- Do not overwrite a binary that is currently running.
- Do not run two benchmarks concurrently.
- Do not kill a running long benchmark (30-minute, 5-hour, or 24-hour run).
- Do not run crawler benchmarks on your local machine, a jump host, or `<build-host>`.
- Do not use root for unbounded concurrency.

See [docs/benchmark.md](./docs/benchmark.md) for the full benchmark methodology, long-run schedule (120s → 660s → 30min → 5h → 24h), counters, charts, and historical results. Benchmark helper scripts live in [`scripts/`](./scripts/):

- [`scripts/dht-bench.sh`](./scripts/dht-bench.sh) — standard real-DHT crawl benchmark
- [`scripts/dht-bench-observe.sh`](./scripts/dht-bench-observe.sh) — `/proc` CPU/RSS/fd/network observer

## Documentation Changes

- Documentation is bilingual: update both Chinese and English versions together:
  - `README.md` ↔ `README.zh-CN.md`
  - `CONTRIBUTING.md` ↔ `CONTRIBUTING.zh-CN.md`
  - `docs/*.md` ↔ `docs/*.en.md`
- Every benchmark result must be recorded in `docs/benchmark.md` and `docs/benchmark.en.md` (and the benchmark history table), with relevant charts and an `optimization-history` note where applicable.
- Update GitHub Pages docs under `docs/` and make sure the Pages workflow still builds successfully.
- Keep public docs free of sensitive information: never commit real internal hostnames, internal domains, IP addresses, private ports, account names, tokens, keys, or credentials. Use placeholders such as `<bench-host>` and `<build-host>`.

## Commit and Pull Request Conventions

- Keep each logical change in its own commit.
- Use concise commit messages with a clear type prefix:
  - `feat: ...`, `fix: ...`, `perf: ...`, `docs: ...`, `ci: ...`, `refactor: ...`, `test: ...`
- For performance changes, include before/after measured numbers in the commit message or PR description.
- Reverted experiments must be documented in the optimization history (for example, a regression on the 30-minute benchmark).
- Do not commit generated binaries, local benchmark result files, secrets, or unrelated formatting changes.

## Security and Public Repository Hygiene

- Never commit secrets, tokens, private keys, credentials, or internal infrastructure details.
- Use placeholder values in docs and examples.
- If you discover a security issue, report it privately to the repository owner rather than opening a public issue with exploit details.

## License

By contributing, you agree that your contributions will be licensed under the MIT License, consistent with the project.
