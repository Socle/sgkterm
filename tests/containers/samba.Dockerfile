# An Active Directory domain controller, served by Samba. Only samba-test.sh
# builds it: it is not part of the servers every check starts.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install --yes --no-install-recommends \
        samba-ad-dc samba-ad-provision \
    && rm -rf /var/lib/apt/lists/* /etc/samba/smb.conf

COPY --chmod=755 scripts/samba.sh scripts/samba-domain.py /scripts/

# As the image of the other servers, which names no administrator: compose.yaml
# runs the controller as root, which it must be to bind the ports of LDAP and
# Kerberos and to own its files.
USER nobody
