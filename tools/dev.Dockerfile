# Linux toolchain used to build, test and check the workspace.
# Keep the Rust version in step with rust-toolchain.toml.
FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578

# renovate: datasource=crate depName=cargo-deny
ARG CARGO_DENY_VERSION=0.22.0
# renovate: datasource=crate depName=cargo-llvm-cov
ARG CARGO_LLVM_COV_VERSION=0.9.2

COPY linux-packages.txt /tmp/linux-packages.txt
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates git jq \
        $(grep -v '^#' /tmp/linux-packages.txt) \
    && rm -rf /var/lib/apt/lists/* /tmp/linux-packages.txt

RUN rustup component add rustfmt clippy llvm-tools-preview \
    && cargo install --locked "cargo-deny@${CARGO_DENY_VERSION}" \
    && cargo install --locked "cargo-llvm-cov@${CARGO_LLVM_COV_VERSION}" \
    && rm -rf /usr/local/cargo/registry

# Volumes mounted on these directories inherit their ownership.
RUN useradd --create-home --uid 1000 dev \
    && mkdir -p /target /usr/local/cargo/registry /usr/local/cargo/git /usr/local/cargo/advisory-dbs \
    && chown -R dev:dev /target /usr/local/cargo

# The git command line handles the large repository of GPUI better than libgit2.
ENV CARGO_TARGET_DIR=/target \
    CARGO_NET_GIT_FETCH_WITH_CLI=true
USER dev
WORKDIR /work
