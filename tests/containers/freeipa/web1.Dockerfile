# web1, a server of the FreeIPA directory: its OpenSSH accepts the Kerberos
# tickets of the realm. Built from the folder of the test servers.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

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
