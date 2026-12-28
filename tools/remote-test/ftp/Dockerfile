# The FTP servers of the tests (PR 12): two servers that behave differently where Hold must not
# suppose (spec, « Renommage sans écrasement », « FTP sans MLSD »):
# - proftpd: MLSD, MLST, MFMT; refuses to rename onto a name taken;
# - vsftpd: LIST only (dates to the minute), no MFMT; renames onto a name taken.
# Each also runs with TLS (proftpd-tls: explicit FTPS, required; vsftpd-tls: implicit FTPS on
# 990), with a certificate signed by itself that start.sh makes at each start; proftpd-noprot
# takes TLS on the control (21 explicit, 990 implicit) but refuses to encrypt the files.
# Built here from Alpine rather than taken from an image of someone else's, to set what each
# one offers. start.sh makes the test account and starts the one named.
FROM alpine:3.22@sha256:49340b346798875b5592e5d420241f2f9cfba5f47e62ebb1446a1b34734e898f
RUN apk add --no-cache proftpd proftpd-mod_tls vsftpd openssl
COPY proftpd.conf /etc/proftpd/hold.conf
COPY proftpd-tls.conf /etc/proftpd/hold-tls.conf
COPY proftpd-noprot.conf /etc/proftpd/hold-noprot.conf
COPY vsftpd.conf /etc/vsftpd/vsftpd.conf
COPY start.sh /start.sh
RUN chmod 755 /start.sh
ENTRYPOINT ["/start.sh"]
