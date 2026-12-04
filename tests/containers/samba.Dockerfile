# An Active Directory domain controller, served by Samba. Only samba-test.sh
# builds it: it is not part of the servers every check starts.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install --yes --no-install-recommends \
        samba-ad-dc samba-ad-provision \
    && rm -rf /var/lib/apt/lists/* /etc/samba/smb.conf

COPY --chmod=755 scripts/samba.sh scripts/samba-domain.py /scripts/

# As the image of the other servers, which names no administrator: compose.yaml
# runs the controller as root, which it must be to bind the ports of LDAP and
# Kerberos and to own its files.
USER nobody
