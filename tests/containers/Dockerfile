# Throwaway test realm: one image for the KDC, the SSH servers and the client.
# Everything runs as one unprivileged user; sshd therefore only lets that user in.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install --yes --no-install-recommends \
        krb5-admin-server krb5-kdc krb5-pkinit krb5-user openssh-client openssh-server openssl \
        microsocks sudo tinyproxy tmux \
    && rm -rf /var/lib/apt/lists/* /etc/ssh/ssh_host_*

# Volumes mounted on these directories inherit their ownership.
RUN useradd --create-home --uid 1000 --shell /bin/sh alice \
    && usermod --password '*' alice \
    && echo 'alice ALL=(ALL) PASSWD: ALL' >/etc/sudoers.d/alice \
    && mkdir -p /keytabs /shared /var/lib/sgkterm-kdc /var/lib/sgkterm-ssh \
    && chown alice /keytabs /shared /var/lib/sgkterm-kdc /var/lib/sgkterm-ssh \
    && ln -sf /var/lib/sgkterm-ssh/krb5.keytab /etc/krb5.keytab

COPY config/krb5.conf /etc/krb5.conf
COPY config/kdc.conf config/kdc.ext config/sshd_config config/sshd_password_config config/tinyproxy.conf /etc/sgkterm/
COPY --chmod=755 scripts/ /scripts/

USER alice
