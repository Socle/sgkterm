# web1, a server of the FreeIPA directory: its OpenSSH accepts the Kerberos
# tickets of the realm. Built from the folder of the test servers.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install --yes --no-install-recommends \
        krb5-user openssh-client openssh-server \
    && rm -rf /var/lib/apt/lists/* /etc/ssh/ssh_host_*

# One unprivileged user runs sshd, which therefore only lets that user in.
RUN useradd --create-home --uid 1000 --shell /bin/sh carol \
    && usermod --password '*' carol \
    && mkdir -p /var/lib/sgkterm-ssh /etc/sgkterm \
    && chown carol /var/lib/sgkterm-ssh \
    && ln -sf /var/lib/sgkterm-ssh/krb5.keytab /etc/krb5.keytab

COPY freeipa/config/web1.krb5.conf /etc/krb5.conf
COPY config/sshd_config /etc/sgkterm/
COPY --chmod=755 freeipa/scripts/web1.sh /scripts/web1.sh

USER carol
