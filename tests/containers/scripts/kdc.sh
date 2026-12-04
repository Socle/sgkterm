#!/bin/sh
# Creates the test realm from scratch, writes the server keytabs, runs the KDC.
set -eu
export KRB5_KDC_PROFILE=/etc/sgkterm/kdc.conf
realm=SGKTERM.TEST
admin() { kadmin.local -r "$realm" -q "$1" >/dev/null; }

# The certificate that proves who the KDC is, signed by an authority between it
# and the root, as realms often are.
if [ ! -f /var/lib/sgkterm-kdc/kdc.pem ]; then
    (
        cd /var/lib/sgkterm-kdc
        umask 077
        openssl req -x509 -newkey rsa:2048 -nodes -days 30 -subj /CN=sgkterm-test-ca \
            -keyout ca.key -out ca.pem 2>/dev/null
        openssl req -newkey rsa:2048 -nodes -subj /CN=sgkterm-test-intermediate \
            -keyout intermediate.key -out intermediate.csr 2>/dev/null
        REALM=$realm openssl x509 -req -in intermediate.csr -CA ca.pem -CAkey ca.key -CAcreateserial \
            -days 30 -extfile /etc/sgkterm/kdc.ext -extensions intermediate_cert \
            -out intermediate.pem 2>/dev/null
        openssl req -newkey rsa:2048 -nodes -subj /CN=kdc.sgkterm.test \
            -keyout kdc.key -out kdc.csr 2>/dev/null
        REALM=$realm openssl x509 -req -in kdc.csr -CA intermediate.pem -CAkey intermediate.key \
            -CAcreateserial \
            -days 30 -extfile /etc/sgkterm/kdc.ext -extensions kdc_cert -out kdc.pem 2>/dev/null
    )
fi

if [ ! -f /var/lib/sgkterm-kdc/principal ]; then
    kdb5_util create -r "$realm" -s -P "$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')" >/dev/null
    admin "addprinc -maxrenewlife 7d +requires_preauth -pw $ALICE_PASSWORD alice"
    admin "addprinc +requires_preauth -maxrenewlife 7d -pw $BOB_PASSWORD bob"
    admin "modprinc -maxrenewlife 7d krbtgt/$realm"
    admin "addprinc -randkey WELLKNOWN/ANONYMOUS"
    rm -f /keytabs/*.keytab
    for name in bastion.sgkterm.test localhost inner.sgkterm.test el9.sgkterm.test el8.sgkterm.test; do
        admin "addprinc -randkey host/$name"
    done
    # Only the bastion is marked as trusted for delegation.
    admin "modprinc +ok_as_delegate host/bastion.sgkterm.test"
    admin "ktadd -k /keytabs/bastion.keytab host/bastion.sgkterm.test host/localhost"
    admin "ktadd -k /keytabs/inner.keytab host/inner.sgkterm.test"
    admin "addprinc -randkey ldap/localhost"
    admin "ktadd -k /keytabs/ldap.keytab ldap/localhost"
    # -norandkey: a second export must not change the key the bastion already holds.
    admin "ktadd -norandkey -k /keytabs/el9.keytab host/el9.sgkterm.test host/localhost"
    admin "ktadd -norandkey -k /keytabs/el8.keytab host/el8.sgkterm.test host/localhost"
fi
exec krb5kdc -n -r "$realm"
