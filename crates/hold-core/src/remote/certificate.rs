//! A TLS certificate refused (spec, « Certificats TLS (FTPS, S3) », decision 10): what the
//! kind found in it, and the texts of its window (maquette Distant, scène `certificat`; the
//! variants for S3 and the reasons by design-ux, qitem-20261227085830-87e52b9a).
//!
//! The kind checks the certificate with Windows' store and reads the certificate itself for
//! what Windows does not say (its names, its dates, whether it signed itself), so that every
//! reason found is said, in the order of [`CertReason`].

use serde::{Deserialize, Serialize};

/// A reason a certificate is refused, one sentence each, said in this order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum CertReason {
    /// Issued for other names than the one Hold connected to.
    WrongName {
        /// Its names, as [`BadCertificate::names`]: `*.autre.fr`, `autre.fr`.
        issued_for: Vec<String>,
        /// `minio.maison.lan`.
        expected: String,
    },
    /// Past its last day.
    Expired {
        /// `12/11/2026`.
        on: String,
    },
    /// Before its first day.
    NotYetValid {
        /// `13/08/2027`.
        from: String,
    },
    /// Signed by the server itself (its issuer is its subject): MinIO, a NAS.
    SelfSigned,
    /// From an authority Windows does not know.
    UnknownAuthority,
    /// Revoked by its authority.
    Revoked,
    /// Another refusal of Windows, in its words.
    Other {
        /// Windows' message.
        message: String,
        /// Its code (`0x800B0109`), when it gave one.
        code: Option<u32>,
    },
}

/// A certificate refused: the connection did not open (decision 10: never without asking).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BadCertificate {
    /// The name Hold connected to (`minio.maison.lan`).
    pub host: String,
    /// The certificate's names (maquette certificat-ip): its `subjectAltName` host names,
    /// then its addresses, each in the certificate's order; its common name only when it has
    /// no `subjectAltName`. `*.autre.fr`, `autre.fr`, `192.0.2.10`.
    pub names: Vec<String>,
    /// Its first day, `13/08/2026`.
    pub valid_from: String,
    /// Its last day, `12/11/2026`.
    pub valid_to: String,
    /// Its SHA-256 fingerprint, 32 bytes `7F:3A:…`: what trusting it notes in the connection
    /// (`trustedCert`). Not a secret.
    pub fingerprint: String,
    /// Why, sorted in the order they are said.
    pub reasons: Vec<CertReason>,
    /// The connection trusted another certificate, and this one Windows refuses too.
    pub trust_changed: bool,
}

/// What the window of a refused certificate says, by the kind that met it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertFor {
    /// FTPS: never down to FTP in clear, said; « l'hébergeur ».
    Ftp,
    /// S3 (and any other): « l'administrateur du serveur ».
    Other,
}

impl BadCertificate {
    /// « Le certificat de ftp.cluster0.exemple.fr n'est pas valide ».
    pub fn title(&self) -> String {
        format!("Le certificat de {} n'est pas valide", self.host)
    }

    /// The sentences above the box: the trust that changed first, then one sentence per
    /// reason, then « Hold ne s'est pas connecté. » once.
    pub fn text(&self, kind: CertFor) -> String {
        let mut out = Vec::new();
        if self.trust_changed {
            // (the day of the trust is not noted in the connection: its short form)
            out.push("Ce n'est plus le certificat auquel vous aviez fait confiance.".to_string());
        }
        let mut reasons = self.reasons.clone();
        reasons.sort();
        reasons.dedup();
        for r in &reasons {
            out.push(reason_text(r));
        }
        out.push(match kind {
            CertFor::Ftp => "Hold ne s'est pas connecté, et ne passe jamais en FTP sans chiffrement à votre place.".to_string(),
            CertFor::Other => "Hold ne s'est pas connecté.".to_string(),
        });
        out.join(" ")
    }

    /// The advice under the box.
    pub fn advice(kind: CertFor) -> &'static str {
        match kind {
            CertFor::Ftp => {
                "Faites confiance à ce certificat seulement si l'hébergeur vous a confirmé ce changement. Hold le redemandera s'il change encore."
            }
            CertFor::Other => {
                "Faites confiance à ce certificat seulement si l'administrateur du serveur vous a confirmé ce changement. Hold le redemandera s'il change encore."
            }
        }
    }

    /// « Nom »: all its names, « , » between them, nothing cut (`*.autre.fr, autre.fr`);
    /// « Noms illisibles » when none could be read (the owner's words, 07:34Z).
    pub fn name(&self) -> String {
        if self.names.is_empty() {
            return "Noms illisibles".to_string();
        }
        self.names.join(", ")
    }

    /// « du 13/08/2026 au 12/11/2026 ».
    pub fn valid(&self) -> String {
        format!("du {} au {}", self.valid_from, self.valid_to)
    }

    /// The fingerprint on two lines of 16 bytes, as the box shows it.
    pub fn fingerprint_lines(&self) -> [String; 2] {
        let bytes: Vec<&str> = self.fingerprint.split(':').collect();
        let half = bytes.len().div_ceil(2);
        [bytes[..half].join(":"), bytes[half..].join(":")]
    }

    /// The name is at fault: « Nom » in coral.
    pub fn name_at_fault(&self) -> bool {
        self.reasons
            .iter()
            .any(|r| matches!(r, CertReason::WrongName { .. }))
    }

    /// A date is at fault: « Valide » in coral.
    pub fn dates_at_fault(&self) -> bool {
        self.reasons.iter().any(|r| {
            matches!(
                r,
                CertReason::Expired { .. } | CertReason::NotYetValid { .. }
            )
        })
    }
}

fn reason_text(r: &CertReason) -> String {
    match r {
        // (no name read: what it is not for, the owner's words)
        CertReason::WrongName {
            issued_for,
            expected,
        } if issued_for.is_empty() => format!("Le certificat n'est pas émis pour {expected}."),
        CertReason::WrongName {
            issued_for,
            expected,
        } => format!(
            "Le certificat est émis pour {}, pas pour {expected}.",
            listed(issued_for)
        ),
        CertReason::Expired { on } => format!("Le certificat a expiré le {on}."),
        CertReason::NotYetValid { from } => {
            format!("Le certificat n'est valide qu'à partir du {from}.")
        }
        CertReason::SelfSigned => "Le certificat est signé par le serveur lui-même.".to_string(),
        CertReason::UnknownAuthority => {
            "Le certificat vient d'une autorité que Windows ne connaît pas.".to_string()
        }
        CertReason::Revoked => "Le certificat a été révoqué.".to_string(),
        CertReason::Other {
            message,
            code: Some(code),
        } => format!("Windows a refusé ce certificat : {message} (0x{code:08X})."),
        CertReason::Other {
            message,
            code: None,
        } => format!("Windows a refusé ce certificat : {message}."),
    }
}

/// « a », « a et b », « a, b et c »; beyond three, the first three and « et N autres »
/// (« et 1 autre » for one more).
pub(crate) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] if names.len() <= 3 => format!("{} et {last}", first.join(", ")),
        _ => {
            let more = names.len() - 3;
            let autres = if more == 1 { "autre" } else { "autres" };
            format!("{} et {more} {autres}", names[..3].join(", "))
        }
    }
}

/// A SHA-256 digest as the connection notes it: `7F:3A:91:…`, 32 bytes in capitals.
pub fn fingerprint(digest: &[u8; 32]) -> String {
    digest
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Whether `noted` (a connection's `trustedCert`, perhaps typed by hand: any case, with or
/// without `:`) is the fingerprint `digest`.
pub fn is_fingerprint(noted: &str, digest: &[u8; 32]) -> bool {
    let hex: String = noted
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_uppercase();
    hex == fingerprint(digest).replace(':', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(reasons: Vec<CertReason>) -> BadCertificate {
        BadCertificate {
            host: "ftp.cluster0.exemple.fr".into(),
            names: vec!["ftp.cluster0.exemple.fr".into()],
            valid_from: "13/08/2026".into(),
            valid_to: "12/11/2026".into(),
            fingerprint: fingerprint(&[0x7F; 32]),
            reasons,
            trust_changed: false,
        }
    }

    #[test]
    fn the_window_says_the_maquette_for_ftp_and_the_short_form_for_s3() {
        let b = bad(vec![CertReason::Expired {
            on: "12/11/2026".into(),
        }]);
        assert_eq!(
            b.title(),
            "Le certificat de ftp.cluster0.exemple.fr n'est pas valide"
        );
        assert_eq!(
            b.text(CertFor::Ftp),
            "Le certificat a expiré le 12/11/2026. Hold ne s'est pas connecté, et ne passe jamais en FTP sans chiffrement à votre place."
        );
        assert_eq!(
            b.text(CertFor::Other),
            "Le certificat a expiré le 12/11/2026. Hold ne s'est pas connecté."
        );
        assert_eq!(b.valid(), "du 13/08/2026 au 12/11/2026");
        assert!(b.dates_at_fault() && !b.name_at_fault());
        assert!(BadCertificate::advice(CertFor::Other).contains("l'administrateur du serveur"));
        assert!(BadCertificate::advice(CertFor::Ftp).contains("l'hébergeur"));
    }

    #[test]
    fn every_reason_is_said_once_in_order_after_a_changed_trust() {
        let mut b = bad(vec![
            CertReason::SelfSigned,
            CertReason::Expired {
                on: "12/11/2026".into(),
            },
            CertReason::WrongName {
                issued_for: vec!["*.autre.fr".into()],
                expected: "minio.maison.lan".into(),
            },
            CertReason::SelfSigned,
        ]);
        b.trust_changed = true;
        assert_eq!(
            b.text(CertFor::Other),
            "Ce n'est plus le certificat auquel vous aviez fait confiance. Le certificat est émis pour *.autre.fr, pas pour minio.maison.lan. Le certificat a expiré le 12/11/2026. Le certificat est signé par le serveur lui-même. Hold ne s'est pas connecté."
        );
        assert!(b.name_at_fault());
        let other = bad(vec![CertReason::Other {
            message: "chaîne incomplète".into(),
            code: Some(0x800B_0109),
        }]);
        assert_eq!(
            other.text(CertFor::Other),
            "Windows a refusé ce certificat : chaîne incomplète (0x800B0109). Hold ne s'est pas connecté."
        );
    }

    /// Maquette certificat-ip: « Nom » lists every name; the reason names one, two, three,
    /// then three and how many more; the title names the server as it was reached.
    #[test]
    fn the_names_are_all_on_nom_and_the_reason_names_three_at_most() {
        let at = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            BadCertificate {
                host: "192.0.2.99".into(),
                names: names.clone(),
                ..bad(vec![CertReason::WrongName {
                    issued_for: names,
                    expected: "192.0.2.99".into(),
                }])
            }
        };
        let one = at(&["srv.exemple.lan"]);
        assert_eq!(one.title(), "Le certificat de 192.0.2.99 n'est pas valide");
        assert_eq!(one.name(), "srv.exemple.lan");
        assert!(one.name_at_fault());
        let reason = |names: &[&str]| {
            at(names)
                .text(CertFor::Ftp)
                .split(". ")
                .next()
                .unwrap()
                .to_string()
        };
        assert_eq!(
            reason(&["srv.exemple.lan"]),
            "Le certificat est émis pour srv.exemple.lan, pas pour 192.0.2.99"
        );
        assert_eq!(
            reason(&["srv.exemple.lan", "192.0.2.10"]),
            "Le certificat est émis pour srv.exemple.lan et 192.0.2.10, pas pour 192.0.2.99"
        );
        assert_eq!(
            reason(&["srv.exemple.lan", "www.exemple.lan", "192.0.2.10"]),
            "Le certificat est émis pour srv.exemple.lan, www.exemple.lan et 192.0.2.10, pas pour 192.0.2.99"
        );
        assert_eq!(
            reason(&[
                "srv.exemple.lan",
                "www.exemple.lan",
                "192.0.2.10",
                "2001:db8::10"
            ]),
            "Le certificat est émis pour srv.exemple.lan, www.exemple.lan, 192.0.2.10 et 1 autre, pas pour 192.0.2.99"
        );
        let five = [
            "srv.exemple.lan",
            "www.exemple.lan",
            "192.0.2.10",
            "192.0.2.11",
            "2001:db8::10",
        ];
        assert_eq!(
            reason(&five),
            "Le certificat est émis pour srv.exemple.lan, www.exemple.lan, 192.0.2.10 et 2 autres, pas pour 192.0.2.99"
        );
        // « Nom »: all of them, nothing cut
        assert_eq!(
            at(&five).name(),
            "srv.exemple.lan, www.exemple.lan, 192.0.2.10, 192.0.2.11, 2001:db8::10"
        );
        // the rest of the window as it was
        assert!(at(&five).text(CertFor::Ftp).ends_with(
            ", pas pour 192.0.2.99. Hold ne s'est pas connecté, et ne passe jamais en FTP sans chiffrement à votre place."
        ));
    }

    /// No name read (a certificate unreadable, or its names unreadable and no common name):
    /// what it is not for, and « Noms illisibles ».
    #[test]
    fn a_certificate_without_a_name_read_says_what_it_is_not_for() {
        let b = BadCertificate {
            host: "192.0.2.99".into(),
            names: Vec::new(),
            ..bad(vec![CertReason::WrongName {
                issued_for: Vec::new(),
                expected: "192.0.2.99".into(),
            }])
        };
        assert_eq!(b.title(), "Le certificat de 192.0.2.99 n'est pas valide");
        assert_eq!(b.name(), "Noms illisibles");
        assert!(b.name_at_fault());
        assert_eq!(
            b.text(CertFor::Ftp),
            "Le certificat n'est pas émis pour 192.0.2.99. Hold ne s'est pas connecté, et ne passe jamais en FTP sans chiffrement à votre place."
        );
        assert_eq!(
            b.text(CertFor::Other),
            "Le certificat n'est pas émis pour 192.0.2.99. Hold ne s'est pas connecté."
        );
    }

    #[test]
    fn a_fingerprint_is_32_bytes_on_two_lines_and_read_back_in_any_form() {
        let mut d = [0u8; 32];
        for (i, b) in d.iter_mut().enumerate() {
            *b = i as u8;
        }
        let f = fingerprint(&d);
        assert_eq!(f.len(), 32 * 3 - 1);
        let b = BadCertificate {
            fingerprint: f.clone(),
            ..bad(vec![])
        };
        let [one, two] = b.fingerprint_lines();
        assert_eq!(one, "00:01:02:03:04:05:06:07:08:09:0A:0B:0C:0D:0E:0F");
        assert_eq!(two, "10:11:12:13:14:15:16:17:18:19:1A:1B:1C:1D:1E:1F");
        assert!(is_fingerprint(&f, &d));
        assert!(is_fingerprint(&f.to_lowercase().replace(':', ""), &d));
        assert!(!is_fingerprint(&fingerprint(&[1; 32]), &d));
        assert!(!is_fingerprint("", &d));
    }
}
