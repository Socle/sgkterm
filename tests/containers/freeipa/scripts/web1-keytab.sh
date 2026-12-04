#!/bin/sh
# Writes into /data/web1.keytab the key web1 proves who it is with.
set -eu
export KRB5CCNAME=/tmp/keytab.ccache
trap 'kdestroy -q 2>/dev/null || true' EXIT
echo "$PASSWORD" | kinit admin >/dev/null
rm -f /data/web1.keytab
(umask 077 && ipa-getkeytab -s ipa.ipa.sgkterm.test -p host/web1.ipa.sgkterm.test -k /data/web1.keytab >/dev/null 2>&1)
[ -s /data/web1.keytab ]
