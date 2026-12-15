#!/bin/sh
# Copied to the Kindle as RUNME.sh and run there by ";log runme": removes the boot hook, so that every boot is Amazon's.
rm -f /mnt/us/voyagex/boot /mnt/us/voyagex/tries

mount -o rw,remount /
rm -f /etc/upstart/voyagex.conf
mount -o ro,remount /
sync

eips 1 1 "voyagex: removed                        "
