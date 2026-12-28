#!/bin/sh
# Makes the test account `mdp` (its password in HOLD_FTP_PASSWORD, from up.sh), with `depot`,
# the folder it writes in, and a public folder for « Anonyme »; then starts the server named
# by $1 (`proftpd`, `vsftpd`, or the same with TLS: `proftpd-tls`, `vsftpd-tls`; or
# `proftpd-noprot`, TLS on the control and `PROT P` refused) in the
# foreground, its passive ports (proftpd.conf, vsftpd.conf) on $2, the container's address.
set -eu

server="$1"
address="$2"

adduser -D -h /home/mdp mdp
echo "mdp:${HOLD_FTP_PASSWORD:?run tools/remote-test/up.sh}" | chpasswd
mkdir -p /home/mdp/depot
chown mdp /home/mdp/depot
# what « Anonyme » sees, read only
mkdir -p /var/ftp/pub
echo "bonjour" > /var/ftp/pub/lisez-moi.txt

# The certificate of the TLS servers: signed by itself, for ftps.exemple.lan and the container's
# address, made at each start (its key never leaves the container).
certificate() {
    mkdir -p /etc/ssl/hold
    openssl req -x509 -newkey rsa:2048 -nodes -days 30 \
        -subj "/CN=ftps.exemple.lan" \
        -addext "subjectAltName=DNS:ftps.exemple.lan,IP:$address" \
        -keyout /etc/ssl/hold/key.pem -out /etc/ssl/hold/cert.pem 2>/dev/null
    chmod 600 /etc/ssl/hold/key.pem
}

case "$server" in
    proftpd)
        # (its passive address is its own: the one given is for vsftpd)
        mkdir -p /run/proftpd
        exec proftpd --nodaemon --config /etc/proftpd/hold.conf
        ;;
    proftpd-tls)
        certificate
        mkdir -p /run/proftpd
        exec proftpd --nodaemon --config /etc/proftpd/hold-tls.conf
        ;;
    proftpd-noprot)
        certificate
        mkdir -p /run/proftpd
        exec proftpd --nodaemon --config /etc/proftpd/hold-noprot.conf
        ;;
    vsftpd)
        exec vsftpd /etc/vsftpd/vsftpd.conf -opasv_address="$address"
        ;;
    vsftpd-tls)
        # implicit FTPS on 990: TLS from the first byte, on the data connections too, which
        # take up the control's TLS session (require_ssl_reuse, vsftpd's default)
        certificate
        exec vsftpd /etc/vsftpd/vsftpd.conf -opasv_address="$address" \
            -olisten_port=990 -ossl_enable=YES -oimplicit_ssl=YES \
            -orsa_cert_file=/etc/ssl/hold/cert.pem -orsa_private_key_file=/etc/ssl/hold/key.pem \
            -oallow_anon_ssl=YES -oforce_local_logins_ssl=YES -oforce_local_data_ssl=YES \
            -orequire_ssl_reuse=YES -ossl_ciphers=HIGH
        ;;
    *)
        echo "start.sh: proftpd, proftpd-tls, proftpd-noprot, vsftpd or vsftpd-tls, not « $server »" >&2
        exit 2
        ;;
esac
