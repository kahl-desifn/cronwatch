# Verification log

Every claim here comes from a command run in this environment. Raw output is in `docs/evidence/`.

## What was verified

| Claim | How | Evidence |
| --- | --- | --- |
| The server starts and answers | real binary, `curl /healthz` | `docs/evidence/e2e.txt` check 01 |
| A job can be created | `POST /checks` returns 201 | `docs/evidence/e2e.txt` check 02 |
| A webhook that is not a URL is refused | `POST /checks` with `not-a-url` returns 400 | `docs/evidence/e2e.txt` check 03 |
| A missed ping produces an alert | a check with a 2 s period, no pings, a real mock webhook records the POST | `docs/evidence/e2e.txt` checks 04-05 |
| The alert fires once, not on every tick | the mock webhook's log holds exactly one line | `docs/evidence/e2e.txt` check 06 |
| Pings stop the alerts | four pings over three seconds, no new webhook calls | `docs/evidence/e2e.txt` check 07 |
| Pinging an unknown job is a 404 | `GET /ping/unknown` | `docs/evidence/e2e.txt` check 08 |
| The dashboard lists jobs | `GET /` contains the job name | `docs/evidence/e2e.txt` check 09 |
| State survives a restart | server killed and restarted on the same database, check and `last_ping` still there | `docs/evidence/e2e.txt` checks 10-11 |
| `status` reads the same database | `cronwatch status --db` | `docs/evidence/e2e.txt` check 12 |
| A database path that cannot be opened fails cleanly | exit code 2 | `docs/evidence/e2e.txt` check 13 |
| A slow webhook does not stall pings | 3 s webhook, ping timed during delivery: 0.0009 s against 4.495 s before the fix | `docs/evidence/e2e.txt` check 09, `docs/bench.txt` |
| The published v0.1.0 Linux artifact works | downloaded the musl tarball, created a check, watched a real webhook receive the alert, pinged it, read the dashboard and `status` | `docs/evidence/release.txt` |
| The late/alert rule is what the README says | unit tests on `is_late` and `alert_due`, including the boundary at `period + grace` | `tests/logic.rs` |
| An edit does not reset a job's history | upsert with a new name and period, `last_ping` unchanged | `tests/logic.rs` |

## Not verified

- **Real cron.** Pings were sent with `curl` from the test script, which is what a cron job would do,
  but no crontab was installed and no real scheduled job was watched.
- **Telegram and Discord.** The payload has a `text` field that both accept, but neither service was
  called: that would need a token and a live account, and the local mock webhook is what the test
  uses.
- **Long silences and clock changes.** Everything ran in seconds; a job whose deadline crosses a
  daylight-saving change or a host clock jump has not been tried.
- **Windows and macOS.** No machine to run them on.

## Research Protocol notes

- **A new check is not instantly late.** The first version set `last_ping` to `NULL`, which meant a
  freshly created job alerted on the next tick before it had a chance to run once. Creating a check
  now records a ping, and a check that has never pinged is never late.
- **One alert per silence.** Without `last_alert`, a quiet job would call the webhook every tick. The
  alert is recorded, and a ping clears the debt, which is what the unit test pins down.
- **State on disk is the point.** A dead-man's switch that forgets on restart is worse than none,
  because it fails quietly; the e2e restarts the server and checks the database, not the process.

- **The audit found the lock held across the webhook.** A ping took 4.495 s while another job's
  alert was being delivered, because the tick called the webhook while holding the store mutex, and
  on one CPU the blocking call also occupied the only runtime worker. A dead-man's switch that stalls
  its own pings turns one slow webhook into a false outage for every other job. The tick now reads the
  due checks under the lock, releases it, sends from a blocking thread, and records the alert after.
  A ping during a 5 s webhook is now 0.9 ms.

## Known limits at 0.1.0

- Single instance, single SQLite file.
- No auth on pings or the dashboard.
- A failed webhook is logged and dropped, not retried.
- Alert latency is up to one tick interval.
