#!/usr/bin/env bash
# Runs every Kani harness on its own, with a time limit, and writes one line per harness.
# usage: scripts/kani.sh <harness crate> <seconds per harness> [seconds for a second try after a timeout]
# Exit status 1 if Kani refutes a body that Pacto accepted. A timeout is reported, not a failure.
set -u
crate="$1"
limit="${2:-120}"
again="${3:-0}"
cd "$crate" || exit 2
: > results.tsv
refuted=0
while read -r harness; do
  [ -z "$harness" ] && continue
  start=$(date +%s)
  timeout "$limit" cargo kani --harness "$harness" > "log.txt" 2>&1
  status=$?
  if [ "$status" -eq 124 ] && [ "$again" -gt 0 ]; then
    timeout "$again" cargo kani --harness "$harness" > "log.txt" 2>&1
    status=$?
  fi
  seconds=$(( $(date +%s) - start ))
  checked=$(grep -c "^Checking harness" log.txt)
  if [ "$status" -eq 124 ]; then
    result="timeout"
  elif [ "$checked" -ne 1 ]; then
    result="not-run($checked)"
  elif grep -q "VERIFICATION:- SUCCESSFUL" log.txt; then
    result="verified"
  elif grep -q "VERIFICATION:- FAILED" log.txt; then
    result="refuted"
    refuted=1
    echo "::group::$harness"; grep -E "Failed Checks|Status: FAILURE" -B4 -A2 log.txt | head -60; echo "::endgroup::"
  else
    result="error($status)"
    echo "::group::$harness"; tail -30 log.txt; echo "::endgroup::"
  fi
  printf '%s\t%s\t%s\n' "$harness" "$result" "$seconds" | tee -a results.tsv
done < harnesses.txt
echo "---"
cut -f2 results.tsv | sed 's/(.*//' | sort | uniq -c
exit "$refuted"
