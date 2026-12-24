#!/usr/bin/env bash
# Memory and processor use of the idle daemon, each second for ten minutes after a minute of
# warm-up (NF-1, NF-2). Run it with the installed daemon linked, one app connected and nothing
# waiting. `--report <file>` judges samples taken earlier.
# Ends with 0 when both budgets are met, 1 when one is missed and 3 when the run says nothing.
set -eu

warm_up=60
measured=600

# Lines of: time in seconds, resident KiB, processor time as `ps` writes it.
report() {
    awk -v warm_up=$warm_up -v measured=$measured '
    function seconds(time,    parts, count, part, total) {
        sub(/^.*-/, "", time)
        count = split(time, parts, ":")
        for (part = 1; part <= count; part++) total = total * 60 + parts[part]
        return total
    }
    function discard(why) { print "discarded: " why; exit 3 }
    NR == 1 { start = $1 }
    $1 >= start + warm_up {
        used = seconds($3)
        if (count && $1 - last > 2) gap = 1
        if (count && used < previous) restarted = 1
        if (!count) { first = $1; first_used = used }
        last = $1
        previous = used
        if ($2 > peak) peak = $2
        count++
    }
    END {
        if (restarted) discard("the process was started again")
        if (gap) discard("a gap between samples")
        span = last - first
        if (!count || span < measured) discard("fewer than ten minutes after warm-up")
        # The peak is per second, so nearly every second has to have been looked at.
        if (count < 0.95 * span) discard("fewer than 95 samples in 100 seconds")
        # Decimal units: 30 MB is 30,000,000 bytes, and `ps` counts in 1024.
        bytes = peak * 1024
        hundredths = int((previous - first_used) * 100 + 0.5)
        memory = bytes <= 30000000
        cpu = 2 * hundredths < span
        printf "samples: %d\nseconds: %d\n", count, span
        printf "peak_memory_mb: %.3f\n", bytes / 1000000
        printf "mean_cpu_percent: %.3f\n", hundredths / span
        print "memory: " (memory ? "passed" : "missed") " (at most 30 MB)"
        print "memory_target: " (bytes <= 15000000 ? "met" : "not met") " (15 MB)"
        print "cpu: " (cpu ? "passed" : "missed") " (below 0.5% of one core)"
        print "result: " (memory && cpu ? "passed" : "missed")
        exit !(memory && cpu)
    }' "$1"
}

if [ "${1-}" = "--report" ]; then
    report "${2:?usage: scripts/measure-idle.sh --report <samples>}"
    exit
fi

pid=$(pgrep -x sig-commd) || {
    echo "measure-idle: sig-commd is not running" >&2
    exit 2
}
[ "$(wc -l <<< "$pid")" -eq 1 ] || {
    echo "measure-idle: more than one sig-commd is running" >&2
    exit 2
}
samples=$(mktemp)
trap 'rm -f "$samples"' EXIT
started=$(date +%s)
echo "measure-idle: sampling for $((warm_up + measured)) seconds" >&2
while (($(date +%s) - started <= warm_up + measured + 1)); do
    used=$(ps -o rss=,time= -p "$pid") || {
        echo "discarded: the process was started again"
        exit 3
    }
    echo "$(date +%s) $used" >> "$samples"
    sleep 1
done

echo "hardware: $(sysctl -n hw.model), $(sysctl -n machdep.cpu.brand_string)"
echo "system: macOS $(sw_vers -productVersion) ($(sw_vers -buildVersion))"
daemon="/Library/Application Support/sig-comm/bin/sig-commd"
sum=$(shasum -a 256 "$daemon" 2> /dev/null | cut -d' ' -f1) || true
echo "daemon_sha256: ${sum:-unknown}"
echo "version: $(/usr/local/bin/sig-comm --version 2> /dev/null || echo unknown)"
echo "workload: idle"
report "$samples"
