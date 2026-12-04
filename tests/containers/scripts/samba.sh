#!/bin/sh
# Makes the domain AD.SGKTERM.TEST at the first start, with the accounts the
# tests expect, then serves it.
set -eu
if [ ! -f /keytabs/ready ]; then
    rm -f /etc/samba/smb.conf
    # The rights of the shared files are kept in a database: writing them to the
    # file system would take a privilege the container does not have.
    samba-tool domain provision --realm=AD.SGKTERM.TEST --domain=SGKTERM \
        --server-role=dc --dns-backend=NONE --host-name=dc \
        --option="vfs objects = dfs_samba4 acl_xattr xattr_tdb" \
        --adminpass="$AD_ADMIN_PASSWORD" >/var/log/provision.log 2>&1 ||
        { tail -30 /var/log/provision.log >&2; exit 1; }
    # The passwords drawn by up.sh hold no capital.
    samba-tool domain passwordsettings set --complexity=off >/dev/null
    samba-tool user create alice "$ALICE_PASSWORD" >/dev/null
    /scripts/samba-domain.py
    samba-tool domain exportkeytab /keytabs/member.keytab --principal=host/localhost >/dev/null
    # Read by the server of the member, which is not root.
    chmod 644 /keytabs/member.keytab
    touch /keytabs/ready
fi
exec samba --interactive --no-process-group
