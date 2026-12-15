#!/bin/sh
# Copied to the Kindle as RUNME.sh and run there by ";log runme": installs the boot hook, arms it and restarts into voyagex.
D=/mnt/us/voyagex
JOB=/etc/upstart/voyagex.conf

mount -o rw,remount /
cp "$D/voyagex.conf" "$JOB" && chmod 644 "$JOB"
mount -o ro,remount /

if cmp -s "$D/voyagex.conf" "$JOB"; then
    touch "$D/boot"
    sync
    eips 1 1 "voyagex: installed, restarting          "
    reboot
else
    eips 1 1 "voyagex: could not write $JOB"
fi
