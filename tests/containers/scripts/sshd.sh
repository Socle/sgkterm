#!/bin/sh
# Runs the SSH server named by $SERVER, with its keytab and a fresh host key.
set -eu
state=/var/lib/sgkterm-ssh
install -m 600 "/keytabs/$SERVER.keytab" "$state/krb5.keytab"
[ -f "$state/host_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C "$SERVER" -f "$state/host_ed25519"
echo "[$SERVER.sgkterm.test]:2222 $(cut -d' ' -f1,2 "$state/host_ed25519.pub")" >"/shared/$SERVER.known_hosts"
(umask 077 && printf '%s\n' "${AUTHORIZED_KEYS:-}" >"$state/authorized_keys")
exec /usr/sbin/sshd -D -e -f /etc/sgkterm/sshd_config
