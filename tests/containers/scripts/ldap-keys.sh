#!/bin/sh
# Gives the directory the SSH keys of the servers that are hosts of it, as
# FreeIPA records the keys of those it enrols.
set -eu
computers=cn=computers,cn=accounts,dc=sgkterm,dc=test
# publish <host entry> <server whose key it is>
publish() {
    key=$(cut -d' ' -f2,3 "/shared/$2.known_hosts")
    ldapmodify -x -H ldap://localhost:1389 -D cn=admin,dc=sgkterm,dc=test \
        -y /var/lib/sgkterm-ldap/root.password >/dev/null <<LDIF
dn: fqdn=$1,$computers
changetype: modify
replace: ipaSshPubKey
ipaSshPubKey: $key
LDIF
}
publish localhost bastion
publish inner.sgkterm.test inner
