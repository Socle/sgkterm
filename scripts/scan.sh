#!/bin/sh
# Trivy scan of the repository: known vulnerabilities, secrets, misconfigurations.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
image=aquasec/trivy:0.77.0@sha256:6c905f47039ccead7e05e9c452b9a880e02d5a410d7eb6b70fa71fd9f7f54a36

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
