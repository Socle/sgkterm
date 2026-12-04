# A directory holding entries shaped as those of FreeIPA, authenticated by the
# test realm. Light enough to run everywhere; FreeIPA itself is in freeipa/.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

# Installing slapd would otherwise configure and start a directory of its own.
RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install --yes --no-install-recommends \
        ldap-utils libsasl2-modules-gssapi-mit slapd \
    && rm -rf /var/lib/apt/lists/* /etc/ldap/slapd.d /var/lib/ldap/*

RUN useradd --create-home --uid 1000 --shell /bin/sh alice \
    && mkdir -p /keytabs /shared /var/lib/sgkterm-ldap /etc/sgkterm \
    && chown alice /keytabs /shared /var/lib/sgkterm-ldap

# MIT would otherwise complete "localhost", the name the directory is reached by,
# with the search domain of the container.
COPY config/krb5.conf /etc/krb5.conf
RUN sed -i 's/^\[libdefaults\]/&\n    qualify_shortname = ""/' /etc/krb5.conf
COPY config/slapd.conf config/ipa.schema config/directory.ldif /etc/sgkterm/
COPY --chmod=755 scripts/ /scripts/

USER alice
