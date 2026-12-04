#!/bin/sh
# Fills the directory from scratch and runs it.
set -eu
state=/var/lib/sgkterm-ldap
export KRB5_KTNAME=/keytabs/ldap.keytab
if [ ! -d "$state/db" ]; then
    (
        umask 077
        od -An -N24 -tx1 /dev/urandom | tr -d ' \n' >"$state/root.password"
        printf 'rootdn cn=admin,dc=sgkterm,dc=test\nrootpw %s\n' "$(cat "$state/root.password")" \
            >"$state/root.conf"
        mkdir "$state/db"
    )
    /usr/sbin/slapadd -f /etc/sgkterm/slapd.conf -l /etc/sgkterm/directory.ldif
fi
exec /usr/sbin/slapd -d 0 -f /etc/sgkterm/slapd.conf -h ldap://0.0.0.0:1389/
