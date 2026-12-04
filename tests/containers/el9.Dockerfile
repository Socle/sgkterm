# The OpenSSH of Enterprise Linux 9, older than Debian's and patched by Red Hat's
# family. Run like the others by one unprivileged user.
FROM almalinux:9-minimal@sha256:4af44be4e5e2a369bec919a213a7c372207f5532f33fff29634ea272ec85b46e

RUN microdnf install --assumeyes krb5-workstation openssh-clients openssh-server shadow-utils \
    && microdnf clean all \
    && rm -f /etc/ssh/ssh_host_*

# Volumes mounted on these directories inherit their ownership.
# bash here, for what is typed only into it.
RUN useradd --create-home --uid 1000 --shell /bin/bash alice \
    && usermod --password '*' alice \
    && mkdir -p /keytabs /shared /var/lib/sgkterm-ssh /etc/sgkterm \
    && chown alice /keytabs /shared /var/lib/sgkterm-ssh \
    && ln -sf /var/lib/sgkterm-ssh/krb5.keytab /etc/krb5.keytab

COPY config/krb5.conf /etc/krb5.conf
COPY config/sshd_config /etc/sgkterm/
COPY --chmod=755 scripts/ /scripts/

USER alice
