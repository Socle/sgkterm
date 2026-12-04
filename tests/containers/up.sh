#!/bin/sh
# Starts the KDC and the SSH servers. Writes what a client on this machine needs
# into .state/: passwords, krb5.conf and known_hosts.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
state=$dir/.state
umask 077
mkdir -p "$state"

# Test passwords and SSH keys, drawn at the first start and removed by down.sh.
random() { od -An -N16 -tx1 /dev/urandom | tr -d ' \n'; }
[ -f "$state/env" ] || printf 'ALICE_PASSWORD=%s\nBOB_PASSWORD=%s\nSSH_PASSWORD=%s\nKEY_PASSPHRASE=%s\n' \
    "$(random)" "$(random)" "$(random)" "$(random)" >"$state/env"
# One plain Ed25519 key, one RSA key protected by a passphrase.
[ -f "$state/id_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C test -f "$state/id_ed25519"
[ -f "$state/id_rsa" ] || ssh-keygen -q -t rsa -b 3072 -C test-rsa -f "$state/id_rsa" \
    -N "$(sed -n 's/^KEY_PASSPHRASE=//p' "$state/env")"
AUTHORIZED_KEYS=$(cat "$state/id_ed25519.pub" "$state/id_rsa.pub")
export AUTHORIZED_KEYS

"$dir/compose.sh" up --build --detach --wait --quiet-pull \
    kdc bastion inner el9 el8 password http-proxy socks-proxy ldap
"$dir/compose.sh" exec -T ldap /scripts/ldap-keys.sh

# Tickets obtained outside SGKterm, for the Kerberos tests: two that work for a
# day, one already expired by the time a test reads it.
# ticket <user> <password variable> <lifetime> <file>
ticket() {
    "$dir/compose.sh" exec -T kdc sh -c \
        "echo \"\$$2\" | kinit -f -l $3 -c FILE:/tmp/ticket $1 >/dev/null &&
            cat /tmp/ticket && rm /tmp/ticket" >"$state/$4"
}
ticket alice ALICE_PASSWORD 10h alice.ccache
ticket bob BOB_PASSWORD 10h bob.ccache
ticket alice ALICE_PASSWORD 1s expired.ccache
# The authority of the KDC, for the anonymous tickets SGKterm asks for.
"$dir/compose.sh" exec -T kdc cat /var/lib/sgkterm-kdc/ca.pem >"$state/ca.pem"
"$dir/compose.sh" exec -T kdc cat /var/lib/sgkterm-kdc/intermediate.pem >"$state/intermediate.pem"

{
    "$dir/compose.sh" exec -T bastion cat /shared/bastion.known_hosts |
        sed "s/^[^ ]*/[127.0.0.1]:${BASTION_PORT:-18022},[localhost]:${BASTION_PORT:-18022}/"
    "$dir/compose.sh" exec -T bastion cat /shared/bastion.known_hosts
    "$dir/compose.sh" exec -T bastion cat /shared/inner.known_hosts
    "$dir/compose.sh" exec -T el9 cat /shared/el9.known_hosts |
        sed "s/^[^ ]*/[127.0.0.1]:${EL9_PORT:-18023},[localhost]:${EL9_PORT:-18023}/"
    "$dir/compose.sh" exec -T el9 cat /shared/el9.known_hosts
    "$dir/compose.sh" exec -T el8 cat /shared/el8.known_hosts |
        sed "s/^[^ ]*/[127.0.0.1]:${EL8_PORT:-18025},[localhost]:${EL8_PORT:-18025}/"
    "$dir/compose.sh" exec -T el8 cat /shared/el8.known_hosts
    "$dir/compose.sh" exec -T password cat /shared/password.known_hosts |
        sed "s/^[^ ]*/[127.0.0.1]:${PASSWORD_PORT:-18024},[localhost]:${PASSWORD_PORT:-18024}/"
} >"$state/known_hosts"

cat >"$state/krb5.conf" <<CONF
[libdefaults]
    default_realm = SGKTERM.TEST
    dns_lookup_kdc = false
    dns_canonicalize_hostname = false
    rdns = false
    # MIT would otherwise complete "localhost" with the search domain of the machine.
    qualify_shortname = ""

[realms]
    SGKTERM.TEST = {
        kdc = 127.0.0.1:${KDC_PORT:-18088}
    }

[domain_realm]
    .sgkterm.test = SGKTERM.TEST
    localhost = SGKTERM.TEST
CONF

echo "On 127.0.0.1: KDC ${KDC_PORT:-18088}, bastion ${BASTION_PORT:-18022}, el9 ${EL9_PORT:-18023},"
echo "el8 ${EL8_PORT:-18025}, password ${PASSWORD_PORT:-18024}, directory ${LDAP_PORT:-18390}."
echo "Client files in $state"
