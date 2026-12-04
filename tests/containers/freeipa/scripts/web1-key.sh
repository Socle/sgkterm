#!/bin/sh
# Records in the directory the SSH key of web1, given as the only argument, as
# the enrolment of a real server does.
set -eu
export KRB5CCNAME=/tmp/key.ccache
trap 'kdestroy -q 2>/dev/null || true' EXIT
echo "$PASSWORD" | kinit admin >/dev/null
ipa host-mod web1.ipa.sgkterm.test --sshpubkey="$1" >/dev/null
