#!/bin/sh
# Run by the voyagex upstart job, which holds Amazon's interface back for as long as this script runs: runs voyagex's sessions for the whole boot.
PATH=/sbin:/bin:/usr/sbin:/usr/bin
D=/mnt/base-us/voyagex
RUN=/var/tmp/voyagex
SELF=/var/tmp/voyagex-start.sh
PORT=/dev/ttyGS0
# The loop device under the userstore, whose own sync alone ends on the flash (session::STORE in crates/funcore).
STORE=/dev/loop/0

# The shell reads from a copy in memory, so that a push of this script changes nothing under it.
[ "$0" = "$SELF" ] || { cp "$0" "$SELF" && exec sh "$SELF"; }

# The statuses a session ends with in order (session::Ending in crates/funcore).
RESTART=3
REBOOT=4
POWEROFF=5
STOCK=6
# The boots in a row that may pass with nobody reaching a session before the rescue takes the next one.
TRIES=3

# The log keeps this boot and the one before it.
[ -f "$D/log" ] && mv -f "$D/log" "$D/log.1"
exec >"$D/log" 2>&1

# Amazon's boot animation draws over the screen until its interface starts, and its cron jobs tend daemons that do not run here.
stop early_progress
stop cron
# The USB port is the console's serial line.
rmmod g_file_storage
modprobe g_serial && udevadm settle

# Answers the console's requests in the binary's place until one of them ends a session (console.rs in crates/funcore owns the lines), so that a binary that does not run can be replaced.
rescue() {
    echo "rescue: $1"
    eips -c
    eips 2 2 "voyagex rescue: $1"
    while :; do
        stty -F "$PORT" raw -echo
        while read -r line; do
            case "$line" in
            "sh "*)
                printed=$(sh -c "${line#sh }" 2>&1 </dev/null)
                code=$?
                [ -n "$printed" ] && printf '%s\n' "$printed" | sed 's/^/|/'
                [ "$code" -eq 0 ] && echo ok || echo "failed $code"
                ;;
            restart) echo ok && return "$RESTART" ;;
            reboot) echo ok && return "$REBOOT" ;;
            poweroff) echo ok && return "$POWEROFF" ;;
            stock) echo ok && return "$STOCK" ;;
            *) echo "unknown command" ;;
            esac
        done <"$PORT" >"$PORT"
        sleep 1
    done
}

tries=$(cat "$D/tries" 2>/dev/null)
case "$tries" in "" | *[!0-9]*) tries=0 ;; esac
tries=$((tries + 1))
echo "$tries" >"$D/tries"
fsync "$D/tries" "$STORE"

status=$RESTART
if [ "$tries" -gt "$TRIES" ]; then
    rescue "nobody reached the last $TRIES boots"
    status=$?
fi

while :; do
    case "$status" in
    "$RESTART")
        date -u "+%Y-%m-%d %H:%M:%S session"
        # The userstore is mounted noexec, so the binary runs from a copy in memory.
        cp "$D/voyagex" "$RUN" && chmod +x "$RUN" && time "$RUN"
        status=$?
        echo "status $status"
        ;;
    "$REBOOT" | "$POWEROFF" | "$STOCK") break ;;
    *)
        rescue "status $status"
        status=$?
        ;;
    esac
done

rm -f "$RUN" "$D/tries"
[ "$status" -eq "$STOCK" ] && rm -f "$D/boot"
sync
fsync "$STORE"
# The log is let go of before Amazon's shutdown unmounts the userstore.
exec >/dev/null 2>&1
case "$status" in
"$POWEROFF") poweroff ;;
*) reboot ;;
esac
# Amazon's interface stays held back until the shutdown ends this script.
while :; do sleep 60; done
