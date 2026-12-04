#!/bin/sh
# Starts FreeIPA, installing and filling it the first time. Writes into .state/
# the passwords and the krb5.conf that a client on this machine needs.
set -eu
dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
state=$dir/.state
umask 077
mkdir -p "$state"

random() { od -An -N16 -tx1 /dev/urandom | tr -d ' \n'; }
[ -f "$state/env" ] ||
    printf 'PASSWORD=%s\nCAROL_PASSWORD=%s\nOMAR_PASSWORD=%s\n' "$(random)" "$(random)" "$(random)" >"$state/env"

"$dir/compose.sh" up --detach --wait --quiet-pull
"$dir/compose.sh" exec -T ipa /scripts/seed.sh

# The authority that signed the certificate of the KDC, for anonymous PKINIT.
"$dir/compose.sh" exec -T ipa cat /etc/ipa/ca.crt >"$state/ca.crt"

# The secret of the token of omar, to compute its one-time codes.
"$dir/compose.sh" exec -T ipa cat /data/sgkterm-otp-secret >"$state/otp-secret"

# web1, a real SSH server behind its name: its keytab goes to it, its key to the
# directory. The keytab is readable by the user of its container, which on Linux
# is not the one running this script; it only opens this throwaway realm.
"$dir/compose.sh" exec -T ipa /scripts/web1-keytab.sh
"$dir/compose.sh" exec -T ipa cat /data/web1.keytab >"$state/web1.keytab"
chmod 644 "$state/web1.keytab"
"$dir/compose.sh" --profile host up --build --detach --wait --quiet-pull web1
"$dir/compose.sh" exec -T ipa /scripts/web1-key.sh \
    "$("$dir/compose.sh" exec -T web1 cut -d' ' -f1,2 /var/lib/sgkterm-ssh/host_ed25519.pub)"

cat >"$state/krb5.conf" <<CONF
[libdefaults]
    default_realm = IPA.SGKTERM.TEST
    dns_lookup_kdc = false
    dns_canonicalize_hostname = false
    rdns = false

[realms]
    IPA.SGKTERM.TEST = {
        kdc = 127.0.0.1:${IPA_KDC_PORT:-18188}
        pkinit_anchors = FILE:$state/ca.crt
    }

[domain_realm]
    .ipa.sgkterm.test = IPA.SGKTERM.TEST
CONF

echo "FreeIPA: KDC on 127.0.0.1:${IPA_KDC_PORT:-18188}, LDAP on 127.0.0.1:${IPA_LDAP_PORT:-18389}; client files in $state"
