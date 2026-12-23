# Contributing

Small, focused changes are welcome. This crate is one binary and a SQLite file.

## Before you open a pull request

Run what CI runs, from the repository root:

```
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
cargo build --release
./scripts/e2e.sh
```

`scripts/e2e.sh` starts the real server, points a check at a real (local) webhook, waits for the job to
go quiet, and restarts the server to prove the state is on disk. A change that passes unit tests can
still fail there.

## Rules this project will not bend

- **One alert per silence.** A quiet job calls the webhook once, not once per tick. `last_alert` and
  the next ping are what enforce it, and `tests/logic.rs` pins the behaviour.
- **A ping must never wait on an alert.** The store lock is not held while a webhook is called; a slow
  webhook must not stall the pings of every other job. There is an e2e check for this.
- **State lives on disk.** A dead-man's switch that forgets on restart fails quietly, which is worse
  than not having one.
- **A brand new check is not instantly late.** It records a ping when it is created.

## Claims need evidence

Every claim in `README.md` or `docs/VERIFICATION.md` should name the command or test that produced it,
and the output belongs in `docs/evidence/`. Performance numbers need the machine and the method next to
them. If something could not be verified, say so in `docs/VERIFICATION.md` instead of leaving the
claim implied.
