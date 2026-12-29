//! The proxy a company's network wants, for what Hold asks over HTTPS (S3, its SSO, the region
//! of a bucket): the one `HTTPS_PROXY` (else `ALL_PROXY`) names, but for the hosts of
//! `NO_PROXY`, read as `curl` and the AWS CLI do. Where the network lets nothing out directly,
//! a request that ignores it is a server that does not answer.
//!
//! Only a proxy spoken to in HTTP (`http://…`) is taken, the only one Hold makes a tunnel
//! through; Windows' own settings and its automatic script (PAC) are not read.

use std::net::IpAddr;
use std::sync::Arc;

use http::{HeaderValue, Uri};
use hyper_util::client::proxy::matcher::Matcher;

/// The proxies of the environment, and whether it names one for HTTPS.
#[derive(Debug, Clone)]
pub struct Proxies(Arc<Matcher>, bool);

/// A proxy to ask for a tunnel (`CONNECT`). Its `Debug` never shows the account.
#[derive(Debug, Clone)]
pub struct Proxy {
    /// Where it is, without any account.
    pub uri: Uri,
    /// The `Proxy-Authorization` of the account written in its address.
    pub auth: Option<HeaderValue>,
}

impl Proxies {
    /// What the environment says now.
    #[must_use]
    pub fn from_env() -> Self {
        let named = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()));
        Self(Arc::new(Matcher::from_env()), named)
    }

    /// The proxy to reach `to` through; `None` to reach it directly: plain HTTP (a service on
    /// the person's own network, or the address a cloud's machine asks its account of), the PC
    /// itself, a host of `NO_PROXY`, or no proxy at all.
    #[must_use]
    pub fn of(&self, to: &Uri) -> Option<Proxy> {
        if to.scheme_str() != Some("https") || is_this_pc(to.host()?) {
            return None;
        }
        let found = self.0.intercept(to)?;
        (found.uri().scheme_str() == Some("http")).then(|| Proxy {
            uri: found.uri().clone(),
            auth: found.basic_auth().cloned(),
        })
    }
}

/// The way to a host that is not spoken to in HTTPS, where the person asked for the PC's proxy.
#[derive(Debug)]
pub enum ToHost {
    By(Proxy),
    /// The PC itself, or a host of `NO_PROXY`.
    Direct,
    /// The PC names no proxy, or one Hold does not speak to.
    NoProxy,
}

impl Proxies {
    /// The way to `host`:`port`, by what `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` say of it.
    #[must_use]
    pub fn to_host(&self, host: &str, port: u16) -> ToHost {
        if is_this_pc(host) {
            return ToHost::Direct;
        }
        let host = match host.contains(':') {
            true => format!("[{host}]"),
            false => host.to_string(),
        };
        let Ok(to) = format!("https://{host}:{port}").parse::<Uri>() else {
            return ToHost::NoProxy;
        };
        match (self.of(&to), self.0.intercept(&to), self.1) {
            (Some(proxy), ..) => ToHost::By(proxy),
            (None, None, true) => ToHost::Direct,
            _ => ToHost::NoProxy,
        }
    }
}

impl Proxy {
    /// Where to connect to it.
    pub(crate) fn at(&self) -> (&str, u16) {
        let host = self.uri.host().unwrap_or_default().trim_matches(['[', ']']);
        (host, self.uri.port_u16().unwrap_or(80))
    }

    /// `proxy.exemple.lan:3128`, for the texts: never its account.
    pub(crate) fn place(&self) -> String {
        let host = self.uri.host().unwrap_or_default();
        format!("{host}:{}", self.at().1)
    }
}

fn is_this_pc(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || (host.trim_matches(['[', ']']).parse::<IpAddr>()).is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(proxy: &str, no: &str, to: &str) -> Option<Proxy> {
        let matcher = Matcher::builder().https(proxy).no(no).build();
        Proxies(Arc::new(matcher), !proxy.is_empty()).of(&to.parse().unwrap())
    }

    #[test]
    fn a_host_asked_by_the_pcs_proxy_says_when_there_is_none() {
        let to = |proxy: &str, no: &str, host: &str| {
            let matcher = Matcher::builder().https(proxy).no(no).build();
            Proxies(Arc::new(matcher), !proxy.is_empty()).to_host(host, 21)
        };
        let proxy = "http://alice:secret@proxy.exemple.lan:3128";
        let ToHost::By(found) = to(proxy, "", "ftp.exemple.fr") else {
            panic!("no proxy");
        };
        assert_eq!(found.place(), "proxy.exemple.lan:3128");
        assert!(matches!(to(proxy, "", "2001:db8::1"), ToHost::By(_)));
        assert!(matches!(
            to(proxy, ".exemple.lan", "ftp.exemple.lan"),
            ToHost::Direct
        ));
        assert!(matches!(to(proxy, "", "127.0.0.1"), ToHost::Direct));
        assert!(matches!(to("", "", "ftp.exemple.fr"), ToHost::NoProxy));
        assert!(matches!(
            to("socks5://192.0.2.1:1080", "", "ftp.exemple.fr"),
            ToHost::NoProxy
        ));
    }

    #[test]
    fn https_goes_through_the_proxy_with_its_account_never_shown() {
        let plain = of("http://proxy.exemple.lan:3128", "", "https://s3.exemple.fr").unwrap();
        assert_eq!(plain.uri.host(), Some("proxy.exemple.lan"));
        assert_eq!(plain.uri.port_u16(), Some(3128));
        assert!(plain.auth.is_none());
        // (a proxy written without its scheme is an HTTP one, as curl reads it)
        assert!(of("proxy.exemple.lan:3128", "", "https://s3.exemple.fr").is_some());

        let account = of(
            "http://alice:secret@proxy.exemple.lan:3128",
            "",
            "https://s3.exemple.fr",
        )
        .unwrap();
        assert_eq!(account.auth.as_ref().unwrap(), "Basic YWxpY2U6c2VjcmV0");
        let shown = format!("{account:?}");
        assert!(
            !shown.contains("secret") && !shown.contains("YWxp"),
            "{shown}"
        );
    }

    #[test]
    fn the_pc_plain_http_and_no_proxy_are_reached_directly() {
        let proxy = "http://proxy.exemple.lan:3128";
        for to in [
            "https://localhost:9443",
            "https://127.0.0.1:9443",
            "https://[::1]:9443",
            "http://minio.exemple.fr:9000",
            "http://169.254.169.254/latest",
        ] {
            assert!(of(proxy, "", to).is_none(), "{to}");
        }
        let no = ".exemple.lan, 192.0.2.0/24";
        assert!(of(proxy, no, "https://s3.exemple.lan").is_none());
        assert!(of(proxy, no, "https://192.0.2.7").is_none());
        assert!(of(proxy, no, "https://s3.exemple.fr").is_some());
        assert!(of(proxy, "*", "https://s3.exemple.fr").is_none());
    }

    #[test]
    fn a_proxy_hold_does_not_speak_is_not_taken() {
        for proxy in ["", "socks5://192.0.2.1:1080", "https://192.0.2.1:3129"] {
            assert!(of(proxy, "", "https://s3.exemple.fr").is_none(), "{proxy}");
        }
    }
}
