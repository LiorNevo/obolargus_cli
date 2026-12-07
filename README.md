# obolargus-cli

Command-line interface for the Obolargus platform. A git submodule of the
parent Obolargus repository. Command surface per
`../specs/001-boilerplate-submodules/contracts/cli-contract.md`.

## Contents

- `src/lib.rs` — clap surface (`Cli`, `Command`, `CliError`, `run`) and
  dispatch. The crate is a library so integration tests can call `run()`.
- `src/main.rs` — 17-line process entry point; maps `Result<(), CliError>` to
  the exit code.
- `src/sync.rs` — `sync` market-data commands.
- `src/temporal.rs` — bitemporal fact/position/valuation commands.
- `src/schema.rs` — data-dictionary JSON Schema export.
- `src/bx_wealth.rs` — BX Wealth corpus organization, import, and migration
  package commands.

## Commands

Top-level:

| Command | Nested verbs | State |
|---|---|---|
| `import` | — | placeholder; acknowledges and exits 0 |
| `eval` | — | placeholder; acknowledges and exits 0 |
| `backtest` | — | placeholder; acknowledges and exits 0 |
| `report` | — | placeholder; acknowledges and exits 0 |
| `sync` | `lookup`, `reconcile`, `load`, `load-range`; bare `sync` is a placeholder that exits 0 | implemented (nested verbs); bare form is a placeholder |
| `temporal` | `facts {get,series,history,profile,coverage,append,retract}`, `verify {parity,lookahead,positions}`, `observations`, `positions`, `valuation`, `retention`, `health` | facts and verify parity/lookahead implemented; the other verbs return not-implemented |
| `schema` | `export` | implemented |
| `bx-wealth` | `organize`, `import`, `datasets {list,show,decide,approve,discard}`, `migrations {keygen,generate,list,show,apply,verify}`, `verify` | implemented |

`--version` prints the crate semver and exits 0. Unknown commands exit
non-zero. Not-implemented verbs exit non-zero and state that explicitly.

## Development

- Tests: `cargo test --all-targets --no-fail-fast`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Coverage: `cargo llvm-cov --all-targets --no-fail-fast` (threshold 90%+)
- Docs: `cargo doc --no-deps`
- Try it: `cargo run -- schema export` or `cargo run -- --help`

From the parent repo: `make test|lint|test-coverage PROJ=obolargus_cli`.
