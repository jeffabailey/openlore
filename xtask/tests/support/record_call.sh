# shellcheck shell=bash
# Sourced into every recording stub, which sets CALLS.
#
# Every write to $CALLS and every read of it by a stub holds one lock, so no
# read overlaps an append. A background poller's stubs append while other stubs
# grep the log. A CI run once lost a whole line that way: the line's bytes were
# zeros, and the lines after it were intact (run 46935739306, check-arch). The
# lock also keeps a line whole, which `echo` and `printf` alone do not: stdio
# can cut a long line into several writes, and another stub's line can land
# between them.
#
# The lock is a directory, because mkdir is atomic everywhere and macOS has no
# flock(1). It spins without `sleep`, because `sleep` can be a stub. No stub is
# killed while it holds the lock, so a lock held for 30 s is a bug: fail loudly.
calls_lock() {
  local deadline=$((SECONDS + 30))
  until mkdir "$CALLS.lock" 2>/dev/null; do
    if [ "$SECONDS" -ge "$deadline" ]; then
      echo "record_call: $CALLS.lock held for 30 s" >&2
      exit 1
    fi
  done
}

calls_unlock() { rmdir "$CALLS.lock"; }

record_call() { # $1 = the line
  calls_lock
  printf '%s\n' "$1" >>"$CALLS"
  calls_unlock
}

# The log so far, on stdout. It is copied before the lock is released, so a
# reader that stops early (`grep -q`) cannot leave the lock behind.
read_calls() {
  local log
  calls_lock
  log=$(cat "$CALLS" 2>/dev/null)
  calls_unlock
  printf '%s\n' "$log"
}
