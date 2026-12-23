#!/usr/bin/env bash
# End-to-end: a real server, a real mock webhook, a real silence, and a restart.
set -uo pipefail

BIN="${BIN:-target/release/cronwatch}"
WORK="$(mktemp -d)"
PORT=$(( ( RANDOM % 2000 ) + 22000 ))
HOOK=$(( PORT + 1 ))
CHECKS=0
FAILS=0
STATUS=0
OUT=""

check() {
  CHECKS=$(( CHECKS + 1 ))
  if eval "$2"; then
    printf 'ok %02d  %s\n' "$CHECKS" "$1"
  else
    printf 'FAIL %02d  %s\n' "$CHECKS" "$1"
    FAILS=$(( FAILS + 1 ))
  fi
}

cleanup() {
  [ -n "${SERVER_PID:-}" ] && kill "$SERVER_PID" 2>/dev/null
  [ -n "${HOOK_PID:-}" ] && kill "$HOOK_PID" 2>/dev/null
  rm -rf "$WORK"
}
trap cleanup EXIT

set -e
echo "binary: $("$BIN" --version)"
python3 scripts/mock_webhook.py "$HOOK" "$WORK/alerts.jsonl" &
HOOK_PID=$!
"$BIN" serve --listen "127.0.0.1:$PORT" --db "$WORK/cronwatch.db" --interval 1 > "$WORK/server.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 100); do
  curl -fsS -m 1 "http://127.0.0.1:$PORT/healthz" > /dev/null 2>&1 && break
  sleep 0.1
done
check "the server starts and answers /healthz" 'curl -fsS -m 2 "http://127.0.0.1:$PORT/healthz" | grep -q ok'

STATUS=$(curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:$PORT/checks" \
  -H 'content-type: application/json' \
  -d "{\"id\":\"backup\",\"name\":\"Nightly backup\",\"period_seconds\":2,\"grace_seconds\":0,\"webhook\":\"http://127.0.0.1:$HOOK/hook\"}")
check "a check can be created" '[ "$STATUS" = "201" ]'

STATUS=$(curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:$PORT/checks" \
  -H 'content-type: application/json' \
  -d '{"id":"bad","name":"Bad","period_seconds":5,"webhook":"not-a-url"}')
check "a bad webhook is refused" '[ "$STATUS" = "400" ]'

for _ in $(seq 1 30); do
  [ -s "$WORK/alerts.jsonl" ] && break
  sleep 0.5
done
check "a missed ping produces an alert" '[ -s "$WORK/alerts.jsonl" ]'
check "the alert names the job" 'grep -q "Nightly backup" "$WORK/alerts.jsonl"'

BEFORE=$(wc -l < "$WORK/alerts.jsonl")
check "the alert fires once, not every tick" '[ "$BEFORE" -eq 1 ]'

for _ in $(seq 1 4); do
  curl -fsS -m 2 "http://127.0.0.1:$PORT/ping/backup" > /dev/null
  sleep 0.7
done
AFTER=$(wc -l < "$WORK/alerts.jsonl" 2>/dev/null || echo 0)
check "pings stop the alerts" '[ "$AFTER" -eq "$BEFORE" ]'

STATUS=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/ping/unknown")
check "pinging an unknown job is a 404" '[ "$STATUS" = "404" ]'

# A slow webhook must not stall the pings of other jobs.
SLOWHOOK=$(( HOOK + 1 ))
python3 scripts/mock_webhook.py "$SLOWHOOK" "$WORK/slow-alerts.jsonl" 3 &
SLOW_PID=$!
curl -s -o /dev/null -X POST "http://127.0.0.1:$PORT/checks" -H 'content-type: application/json' \
  -d "{\"id\":\"slowhook\",\"name\":\"Slow webhook\",\"period_seconds\":1,\"grace_seconds\":0,\"webhook\":\"http://127.0.0.1:$SLOWHOOK/hook\"}"
sleep 2.5
PING_TIME=$(curl -s -o /dev/null -w '%{time_total}' -m 5 "http://127.0.0.1:$PORT/ping/backup")
check "a ping stays instant while a slow webhook is being called" \
  'python3 -c "import sys; sys.exit(0 if float(\"$PING_TIME\") < 1.0 else 1)"'
kill "$SLOW_PID" 2>/dev/null

OUT=$(curl -fsS -m 2 "http://127.0.0.1:$PORT/")
check "the dashboard lists the job" 'printf "%s" "$OUT" | grep -q "Nightly backup"'

kill "$SERVER_PID" 2>/dev/null; wait "$SERVER_PID" 2>/dev/null || true
"$BIN" serve --listen "127.0.0.1:$PORT" --db "$WORK/cronwatch.db" --interval 1 > "$WORK/server2.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 100); do
  curl -fsS -m 1 "http://127.0.0.1:$PORT/healthz" > /dev/null 2>&1 && break
  sleep 0.1
done
OUT=$(curl -fsS -m 2 "http://127.0.0.1:$PORT/checks")
check "the check survived a restart" 'printf "%s" "$OUT" | grep -q "Nightly backup"'
check "the last ping survived a restart" 'printf "%s" "$OUT" | python3 -c "import json,sys; d=json.load(sys.stdin); sys.exit(0 if d[\"checks\"][0][\"last_ping\"] else 1)"'

OUT=$("$BIN" status --db "$WORK/cronwatch.db")
check "the status command reads the same database" 'printf "%s" "$OUT" | grep -q "Nightly backup"'

set +e
"$BIN" status --db "$WORK/missing-dir/db.sqlite" > /dev/null 2>&1
STATUS=$?
set -e
check "a database path that cannot be opened is a clean failure" '[ "$STATUS" -eq 2 ]'

echo "----"
echo "e2e: $CHECKS checks, $FAILS failures"
[ "$FAILS" -eq 0 ]
