#!/bin/bash
# Starts the test servers of the remote sources (compose.yaml), for
#   HOLD_REMOTE_TESTS=1 cargo test -p hold-remote -- --ignored
# `tools/remote-test/up.sh down` stops them and removes their network.
#
# Refuses to start when 10.80.15.0/24 (SFTP) or 10.80.16.0/24 (FTP) is already taken by another
# network: the subnets are never chosen by Docker, so that they never collide with a network the
# machine already uses. Makes, once, the test accounts' key and password in
# keys/, which git ignores: nothing secret is in the repository, not even a test one.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# each subnet and its own network
declare -A ours=([10.80.15.0/24]=hold-remote-test [10.80.16.0/24]=hold-remote-ftp)
keys="$here/keys"

if [[ "${1:-}" == "down" ]]; then
    HOLD_SFTP_PASSWORD=unused HOLD_S3_SECRET=unused \
        docker compose -f "$here/compose.yaml" down --remove-orphans
    exit 0
fi

# the networks there are, and their subnets
while read -r name subnets; do
    for s in $subnets; do
        if [[ -n "${ours[$s]:-}" && "${ours[$s]}" != "$name" ]]; then
            echo "up.sh: $s is already the subnet of the network « $name »: not started." >&2
            echo "up.sh: free it, or change the subnet in compose.yaml and here (never one Docker picks)." >&2
            exit 1
        fi
    done
done < <(docker network inspect --format '{{.Name}} {{range .IPAM.Config}}{{.Subnet}} {{end}}' $(docker network ls -q))

mkdir -p "$keys"
chmod 700 "$keys"
if [[ ! -f "$keys/cle" ]]; then
    ssh-keygen -q -t ed25519 -N "" -C hold-remote-test -f "$keys/cle"
fi
if [[ ! -f "$keys/password" ]]; then
    (umask 077 && head -c 18 /dev/urandom | base64 | tr -d '/+=' > "$keys/password")
fi
if [[ ! -f "$keys/s3-secret" ]]; then
    (umask 077 && head -c 24 /dev/urandom | base64 | tr -d '/+=' > "$keys/s3-secret")
fi

if [[ ! -f "$keys/tls/public.crt" ]]; then
    # (a throwaway key the container reads as another user: the folder is git's ignored keys/)
    mkdir -p "$keys/tls"
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 3650 \
        -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" \
        -addext "basicConstraints=critical,CA:FALSE" \
        -keyout "$keys/tls/private.key" -out "$keys/tls/public.crt" 2>/dev/null
    chmod 755 "$keys/tls" && chmod 644 "$keys/tls/private.key" "$keys/tls/public.crt"
fi

HOLD_SFTP_PASSWORD="$(cat "$keys/password")" HOLD_S3_SECRET="$(cat "$keys/s3-secret")" \
    docker compose -f "$here/compose.yaml" up -d --build --wait
echo "up.sh: SFTP on 127.0.0.1:${HOLD_SFTP_PORT:-2222} (accounts mdp, cle), and behind the"
echo "up.sh: bastion on 127.0.0.1:2224 (account rebond); FTP on 10.80.16.10 (proftpd) and"
echo "up.sh: 10.80.16.11 (vsftpd), port 21 (account mdp, and anonymous); S3 on 127.0.0.1:9000,"
echo "up.sh: HTTPS on 9443 and with If-Match on 9002 (key hold). Then:"
echo "  HOLD_REMOTE_TESTS=1 cargo test -p hold-remote -- --ignored"
