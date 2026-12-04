#!/bin/sh
# Runs the only server that checks passwords. Reading them needs root, so this
# server alone runs as root, inside its container.
set -eu
state=/var/lib/sgkterm-ssh
echo "alice:$SSH_PASSWORD" | chpasswd
[ -f "$state/host_ed25519" ] || ssh-keygen -q -t ed25519 -N '' -C password -f "$state/host_ed25519"
echo "[password.sgkterm.test]:2222 $(cut -d' ' -f1,2 "$state/host_ed25519.pub")" >/shared/password.known_hosts
# Privilege separation directory of a root sshd.
mkdir -p /run/sshd
exec /usr/sbin/sshd -D -e -f /etc/sgkterm/sshd_password_config
