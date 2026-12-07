#!/bin/sh
# Fills the new directory: two users, two hosts with their SSH keys, and one HBAC
# rule that lets the web administrators into the web servers only.
set -eu
export KRB5CCNAME=/tmp/seed.ccache
trap 'kdestroy -q 2>/dev/null || true' EXIT
domain=ipa.sgkterm.test

echo "$PASSWORD" | kinit admin >/dev/null

# A password set by an administrator is born expired; the date given instead
# must stay inside the maximum life of the password policy, so it is drawn
# from today rather than written down.
not_expired=$(date -u -d '+30 days' +%Y%m%d%H%M%SZ)

# omar signs in with a password followed by a one-time code.
if ! ipa user-show omar >/dev/null 2>&1; then
    ipa user-add omar --first=Omar --last=Test --user-auth-type=otp >/dev/null
    printf '%s\n%s\n' "$OMAR_PASSWORD" "$OMAR_PASSWORD" | ipa passwd omar >/dev/null
    ipa user-mod omar --setattr=krbPasswordExpiration=$not_expired >/dev/null
    # The token secret is only shown once, inside the address of its QR code.
    (
        umask 077
        ipa otptoken-add --type=totp --owner=omar --algo=sha1 --digits=6 --interval=30 --no-qrcode |
            sed -n 's/.*[?&]secret=\([A-Z2-7]*\).*/\1/p' >/data/sgkterm-otp-secret
    )
    [ -s /data/sgkterm-otp-secret ]
fi

# The last object this script creates marks the directory as filled.
ipa hbacrule-show webadmins_ssh >/dev/null 2>&1 && exit 0

ipa user-add carol --first=Carol --last=Test >/dev/null
ipa user-add dave --first=Dave --last=Test >/dev/null
printf '%s\n%s\n' "$CAROL_PASSWORD" "$CAROL_PASSWORD" | ipa passwd carol >/dev/null
ipa user-mod carol --setattr=krbPasswordExpiration=$not_expired >/dev/null
ipa group-add webadmins >/dev/null
ipa group-add-member webadmins --users=carol >/dev/null

ipa hostgroup-add web >/dev/null
# The image holds no OpenSSH: draw a key and keep only its public half.
host_key() {
    python3 -I -c '
from cryptography.hazmat.primitives import serialization as s
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
key = Ed25519PrivateKey.generate().public_key()
print(key.public_bytes(s.Encoding.OpenSSH, s.PublicFormat.OpenSSH).decode())'
}
for name in web1 db1; do
    public_key=$(host_key)
    ipa host-add "$name.$domain" --force --sshpubkey="$public_key" >/dev/null
done
ipa hostgroup-add-member web --hosts="web1.$domain" >/dev/null

ipa hbacrule-disable allow_all >/dev/null
ipa hbacrule-add webadmins_ssh >/dev/null
ipa hbacrule-add-user webadmins_ssh --groups=webadmins >/dev/null
ipa hbacrule-add-host webadmins_ssh --hostgroups=web >/dev/null
ipa hbacrule-add-service webadmins_ssh --hbacsvcs=sshd >/dev/null
