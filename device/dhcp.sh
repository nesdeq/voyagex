#!/bin/sh
# Run by udhcpc for each event of its lease: sets the address, the route and the name servers, and prints the lease for voyagex to read.
PATH=/sbin:/bin:/usr/sbin:/usr/bin
case "$1" in
deconfig)
    ifconfig "$interface" 0.0.0.0
    ;;
bound | renew)
    ifconfig "$interface" "$ip" netmask "$subnet"
    while route del default dev "$interface" 2>/dev/null; do :; done
    for gateway in $router; do
        route add default gw "$gateway" dev "$interface"
        break
    done
    : >/var/run/resolv.conf
    for server in $dns; do
        echo "nameserver $server" >>/var/run/resolv.conf
    done
    echo "lease $ip $router $dns"
    ;;
esac
