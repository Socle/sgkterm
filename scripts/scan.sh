#!/bin/sh
# Trivy scan of the repository: known vulnerabilities, secrets, misconfigurations.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
image=aquasec/trivy:0.76.2@sha256:8f6bb947dbc528902e11f2f5be52f7b519f6a39d5d148f41166f2040499768fb

exec docker run --rm \
    --volume "$root:/work:ro" \
    --volume sgkterm-trivy-cache:/root/.cache/trivy \
    "$image" filesystem \
    --scanners vuln,secret,misconfig \
    --severity MEDIUM,HIGH,CRITICAL \
    --exit-code 1 \
    --ignorefile /work/.trivyignore.yaml \
    --skip-dirs target \
    --skip-dirs .kerberos \
    /work
