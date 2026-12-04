# The OpenSSH 8 of Enterprise Linux 8, still widespread, patched by Red Hat's
# family. Run like the others by one unprivileged user.
FROM almalinux:8-minimal@sha256:771e3223b49005328247f22e21f41164dab2f5c3f80ba06f6f970cfd0fb3691a

RUN microdnf install --assumeyes krb5-workstation openssh-clients openssh-server shadow-utils \
    && microdnf clean all \
    && rm -f /etc/ssh/ssh_host_*

# Volumes mounted on these directories inherit their ownership.
RUN useradd --create-home --uid 1000 --shell /bin/sh alice \
    && usermod --password '*' alice \
    && mkdir -p /keytabs /shared /var/lib/sgkterm-ssh /etc/sgkterm \
    && chown alice /keytabs /shared /var/lib/sgkterm-ssh \
    && ln -sf /var/lib/sgkterm-ssh/krb5.keytab /etc/krb5.keytab

COPY config/krb5.conf /etc/krb5.conf
COPY config/sshd_config /etc/sgkterm/
COPY --chmod=755 scripts/ /scripts/

USER alice
