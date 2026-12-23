# cronwatch

A dead-man's switch for cron jobs. Each job pings a URL when it runs; if the pings stop, cronwatch
calls a webhook. State lives in SQLite, so a restart does not forget which job has gone quiet.

```
$ cronwatch serve --listen 127.0.0.1:8081 --db cronwatch.db

# once, for each job
$ curl -X POST localhost:8081/checks -H 'content-type: application/json' -d '{
    "id":"backup","name":"Nightly backup","period_seconds":86400,
    "grace_seconds":3600,"webhook":"http://127.0.0.1:9000/hook"}'

# at the end of the cron job
$ curl -fsS localhost:8081/ping/backup

# when the pings stop, the webhook receives this
{"id":"backup","name":"Nightly backup","silence_seconds":90100,"deadline_seconds":90000,
 "text":"Nightly backup has not pinged for 90100s (deadline 90000s)"}
```

Open `http://127.0.0.1:8081/` for a dashboard: every job, when it last pinged, and whether it is late.

## Why

Cron does not tell you when a job silently stops running. A ping endpoint plus a deadline is the
smallest thing that does, and it needs no agent on the machine being watched: a job that can `curl`
can be watched.

## Install

Download the archive for your platform from the
[latest release](https://github.com/kahl-desifn/cronwatch/releases/latest). Linux builds are static
musl binaries; Windows builds are `x86_64-pc-windows-msvc`. macOS builds are not published because
the macOS runners for this repository are cancelled in the queue. Build from source with
`cargo build --release` (Rust 1.89 or newer).

## Commands

| Command | What it does |
| --- | --- |
| `cronwatch serve --listen ADDR --db FILE` | Run the HTTP server, the dashboard and the alert loop (`--interval` seconds between checks, default 5) |
| `cronwatch tick --db FILE` | Run one alert pass and exit, for a cron job that only needs the alerting |
| `cronwatch status --db FILE` | Print each job, its silence and whether it is late |

| Endpoint | What it does |
| --- | --- |
| `GET /ping/{id}` or `POST /ping/{id}` | Record a ping; 404 if the id is unknown |
| `GET /checks` | Every job as JSON, with `last_ping`, `last_alert` and the server's `now` |
| `POST /checks` | Create or update a job (`id`, `name`, `period_seconds`, `grace_seconds`, `webhook`) |
| `GET /` | The dashboard |
| `GET /healthz` | `ok` |

## How the alerting works

```mermaid
flowchart LR
    C[cron job] -->|GET /ping/id| S[server]
    S -->|upsert last_ping| D[(SQLite)]
    T[tick every N seconds] -->|read checks| D
    T -->|late and not alerted since last ping| W[webhook POST]
    W -->|mark last_alert| D
    B[browser] -->|GET /| S
```

A job is late when `now - last_ping > period_seconds + grace_seconds`. An alert is owed once per
silence: after it fires, `last_alert` is recorded, and the next ping clears the debt. A job that has
never pinged is not late, because a brand new check should not page anyone.

## Performance

One vCPU, everything local, `curl -w '%{time_total}'` against the release binary:

| Request | Time |
| --- | --- |
| `GET /ping/{id}`, nothing else happening | 0.4 ms |
| `GET /ping/{id}` while a 5 s webhook is being delivered | 0.9 ms |

The second row is the one that matters. The first version held the store lock while it called the
webhook, so a ping waited 4.495 s behind another job's slow webhook, and on one CPU the blocking call
also occupied the only runtime worker. A dead-man's switch that stalls its own pings turns one slow
webhook into a false outage for every other job. Method and before/after: `docs/bench.txt`.

## Limits

- One process, one SQLite file. No clustering, no shared state between instances.
- The webhook is a plain JSON `POST`; Telegram and Discord both accept a JSON body with a `text`
  field through their own webhook URLs, which is why `text` is in the payload. Nothing
  platform-specific is implemented or tested.
- No authentication on the ping or dashboard endpoints: run it on a private network or behind a proxy
  that does that for you.
- Alerts are sent from the tick loop, so the delay between the deadline and the alert is up to
  `--interval` seconds.
- If the webhook is down, the alert is logged to stderr and the check is still marked alerted, so a
  dead webhook loses that alert instead of retrying it. Retrying is on the roadmap.

## Roadmap

- Retry a failed webhook with backoff instead of dropping it.
- A token per check, so a ping URL cannot be guessed.
- Prometheus metrics and a `--json` status output.
- Alert when a job pings but takes too long, not only when it goes silent.

## Development

```
cargo test --all
cargo clippy --all-targets --all-features -- -D warnings
./scripts/e2e.sh      # real server, real mock webhook, real silence, real restart
```

`docs/VERIFICATION.md` lists what has actually been run and what has not. MIT licensed.
