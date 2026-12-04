#!/bin/sh
# Runs in the FreeIPA container and checks the directory that later work reads.
set -eu
export KRB5CCNAME=/tmp/check.ccache
trap 'kdestroy -q 2>/dev/null || true' EXIT
domain=ipa.sgkterm.test

failures=0
# expect <description> <text expected in the output> <command...>
expect() {
    description=$1
    expected=$2
    shift 2
    output=$("$@" 2>&1) || true
    if printf '%s\n' "$output" | grep -qF -- "$expected"; then
        echo "ok: $description"
    else
        echo "FAILED: $description" >&2
        printf '%s\n' "$output" | sed 's/^/    /' >&2
        failures=$((failures + 1))
    fi
}
access() { ipa hbactest --user="$1" --host="$2.$domain" --service=sshd; }

expect "every service runs" "ipa: INFO: The ipactl command was successful" ipactl status
echo "$PASSWORD" | kinit admin >/dev/null
expect "carol may use SSH on web1" "Access granted: True" access carol web1
expect "carol may not use SSH on db1" "Access granted: False" access carol db1
expect "dave may not use SSH on web1" "Access granted: False" access dave web1
expect "the directory publishes the host key of web1" "ssh-ed25519" ipa host-show "web1.$domain"
kdestroy -q
expect "carol, an ordinary user, obtains a ticket" "Default principal: carol@IPA.SGKTERM.TEST" \
    sh -c 'echo "$CAROL_PASSWORD" | kinit carol >/dev/null && klist'

# omar must give a one-time code, over a channel armoured by an anonymous ticket.
kinit -c /tmp/armor.ccache -n >/dev/null
trap 'kdestroy -q 2>/dev/null || true; rm -f /tmp/armor.ccache /tmp/omar.ccache' EXIT
omar() { printf '%s\n' "$1" | kinit -T /tmp/armor.ccache -c /tmp/omar.ccache omar && klist -c /tmp/omar.ccache; }
expect "omar's password alone is refused" "Preauthentication failed" omar "$OMAR_PASSWORD"
# A code works once: wait for one that no earlier run can have used.
sleep $((31 - $(date +%s) % 30))
expect "omar obtains a ticket with a one-time code" "Default principal: omar@IPA.SGKTERM.TEST" \
    omar "$OMAR_PASSWORD$(/scripts/totp.py)"

[ "$failures" -eq 0 ] || { echo "$failures check(s) failed" >&2; exit 1; }
