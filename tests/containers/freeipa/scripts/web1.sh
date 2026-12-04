#!/bin/sh
# Runs the SSH server of web1 with its keytab and a fresh host key.
set -eu
state=/var/lib/sgkterm-ssh
install -m 600 /keytab/web1.keytab "$state/krb5.keytab"
[ -f "$state/host_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C web1 -f "$state/host_ed25519"
: >"$state/authorized_keys"
exec /usr/sbin/sshd -D -e -f /etc/sgkterm/sshd_config
