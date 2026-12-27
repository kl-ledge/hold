#!/bin/sh
# Makes the test account `mdp` (its password in HOLD_FTP_PASSWORD, from up.sh), with `depot`,
# the folder it writes in, and a public folder for « Anonyme »; then starts the server named
# by $1 (`proftpd` or `vsftpd`) in the foreground, its passive ports (proftpd.conf,
# vsftpd.conf) on $2, the container's address.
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

case "$server" in
    proftpd)
        # (its passive address is its own: the one given is for vsftpd)
        mkdir -p /run/proftpd
        exec proftpd --nodaemon --config /etc/proftpd/hold.conf
        ;;
    vsftpd)
        exec vsftpd /etc/vsftpd/vsftpd.conf -opasv_address="$address"
        ;;
    *)
        echo "start.sh: proftpd or vsftpd, not « $server »" >&2
        exit 2
        ;;
esac
