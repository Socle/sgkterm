# Machine that makes the Linux packages and their signed repositories: the
# libraries the program is linked against (for dpkg-shlibdeps to read), and
# the tools of both families. Nothing is compiled here.
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0

COPY linux-packages.txt /tmp/linux-packages.txt
RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        apt-utils binutils createrepo-c dpkg-dev gnupg rpm \
        $(grep -v '^#' /tmp/linux-packages.txt | grep -v -e clang -e pkg-config) \
    && rm -rf /var/lib/apt/lists/* /tmp/linux-packages.txt

# The script runs as the user of the machine that starts it; this one is only
# what nothing else is asked for.
RUN useradd --create-home --uid 1000 packager
USER packager
