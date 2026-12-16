#!/bin/sh
# Trivy scan of the repository: known vulnerabilities, secrets, misconfigurations.
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
image=aquasec/trivy:0.77.0@sha256:6c905f47039ccead7e05e9c452b9a880e02d5a410d7eb6b70fa71fd9f7f54a36

# The registry refuses pulls now and then (429 Too Many Requests), most of all
# from the shared addresses of CI: the image is pulled apart, with a few tries.
attempt=1
until docker pull --quiet "$image" >/dev/null; do
    if [ "$attempt" -ge 5 ]; then
        echo "scan: the image of Trivy could not be pulled" >&2
        exit 1
    fi
    sleep $((attempt * 20))
    attempt=$((attempt + 1))
done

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
