# A directory holding entries shaped as those of FreeIPA, authenticated by the
# test realm. Light enough to run everywhere; FreeIPA itself is in freeipa/.
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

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
