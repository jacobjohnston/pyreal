//! Where a server's published records are: the base address, and which ones this client asks.
//!
//! - The base of a server that names none is `http://host:port/ac-overlay`: plain HTTP at the
//!   game's own address, which is no weaker than the game's own messages from it.
//! - Any other base is `https://`. Plain HTTP is taken only at the game's own host or this
//!   machine.
//! - A base is a scheme, a host of letters, digits, dots and dashes, an optional port and a path
//!   of unreserved characters: no user name, no query, no fragment. The patch reads the same.

/// The path of a server's records at its own address.
pub const DEFAULT_PATH: &str = "/ac-overlay";

/// A base address, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    secure: bool,
    host: String,
    port: u16,
    /// Empty, or a path starting with `/` and not ending in one.
    path: String,
}

/// Why an address is not a base this client asks.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("it is not an http or https address")]
    Scheme,
    #[error("its host is not a plain host name")]
    Host,
    #[error("its port is not a port")]
    Port,
    #[error("its path holds characters an address here may not")]
    Path,
    #[error("it is plain http to another host than the game's own")]
    PlainElsewhere,
}

fn host_ok(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 120
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn is_this_machine(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

impl Base {
    /// The base of the server at `host`:`port` that names none.
    ///
    /// # Errors
    /// [`AddressError::Host`] for a host that is no plain host name.
    pub fn at_game_address(host: &str, port: u16) -> Result<Self, AddressError> {
        if !host_ok(host) {
            return Err(AddressError::Host);
        }
        Ok(Self {
            secure: false,
            host: host.to_ascii_lowercase(),
            port,
            path: DEFAULT_PATH.to_owned(),
        })
    }

    /// The base `url` names.
    ///
    /// # Errors
    /// Any [`AddressError`] but [`AddressError::PlainElsewhere`], which [`Self::allowed_for`]
    /// tells.
    pub fn parse(url: &str) -> Result<Self, AddressError> {
        let (secure, rest) = if let Some(r) = strip_prefix_ignoring_case(url, "https://") {
            (true, r)
        } else if let Some(r) = strip_prefix_ignoring_case(url, "http://") {
            (false, r)
        } else {
            return Err(AddressError::Scheme);
        };
        let split = rest.find('/').unwrap_or(rest.len());
        let (authority, path) = rest.split_at(split);
        let (host, port) = authority
            .split_once(':')
            .map_or((authority, None), |(h, p)| (h, Some(p)));
        if !host_ok(host) {
            return Err(AddressError::Host);
        }
        let port = match port {
            Some(p) => {
                let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
                let port = p.parse::<u16>().ok().filter(|n| digits && *n != 0);
                port.ok_or(AddressError::Port)?
            }
            None if secure => 443,
            None => 80,
        };
        let plain = path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/'));
        if !plain || path.len() > 180 || path.split('/').any(|part| part == "." || part == "..") {
            return Err(AddressError::Path);
        }
        Ok(Self {
            secure,
            host: host.to_ascii_lowercase(),
            port,
            path: path.trim_end_matches('/').to_owned(),
        })
    }

    /// This base, when it is one a client connected to the game at `game_host` asks: `https://`
    /// anywhere, plain HTTP at that host or this machine.
    ///
    /// # Errors
    /// [`AddressError::PlainElsewhere`].
    pub fn allowed_for(self, game_host: &str) -> Result<Self, AddressError> {
        if self.secure || self.host.eq_ignore_ascii_case(game_host) || is_this_machine(&self.host) {
            Ok(self)
        } else {
            Err(AddressError::PlainElsewhere)
        }
    }

    /// Whether it is `https://`.
    #[must_use]
    pub fn is_secure(&self) -> bool {
        self.secure
    }

    /// Its host, in lower case.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The base as an address, with no slash at its end. Two spellings of one base give the same.
    #[must_use]
    pub fn url(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        let usual = if self.secure { 443 } else { 80 };
        if self.port == usual {
            format!("{scheme}://{}{}", self.host, self.path)
        } else {
            format!("{scheme}://{}:{}{}", self.host, self.port, self.path)
        }
    }

    /// Where its manifest is.
    #[must_use]
    pub fn manifest_url(&self) -> String {
        format!("{}/manifest", self.url())
    }

    /// Where the server hears that this address shows its records.
    #[must_use]
    pub fn hello_url(&self) -> String {
        format!("{}/hello", self.url())
    }

    /// Where record `id` is.
    #[must_use]
    pub fn record_url(&self, id: u32) -> String {
        format!("{}/rec/{id:08X}", self.url())
    }
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_names_no_base_is_asked_at_its_game_address() {
        let b = Base::at_game_address("Play.Example.org", 9000).expect("a host");
        assert_eq!(b.url(), "http://play.example.org:9000/ac-overlay");
        assert_eq!(
            b.manifest_url(),
            "http://play.example.org:9000/ac-overlay/manifest"
        );
        assert_eq!(
            b.record_url(0x0600_f819),
            "http://play.example.org:9000/ac-overlay/rec/0600F819"
        );
        assert!(b.allowed_for("play.example.org").is_ok());
        assert_eq!(
            Base::at_game_address("a host", 9000),
            Err(AddressError::Host)
        );
    }

    #[test]
    fn two_spellings_of_one_base_are_the_same() {
        let a = Base::parse("HTTPS://Example.org:443/overlay/").expect("a base");
        let b = Base::parse("https://example.org/overlay").expect("a base");
        assert_eq!(a.url(), "https://example.org/overlay");
        assert_eq!(a, b);
        assert!(a.is_secure());
        assert_eq!(a.host(), "example.org");
    }

    #[test]
    fn plain_http_is_taken_only_at_the_games_host_or_this_machine() {
        let elsewhere = Base::parse("http://files.example.org/overlay").expect("a base");
        assert_eq!(
            elsewhere.clone().allowed_for("play.example.org"),
            Err(AddressError::PlainElsewhere)
        );
        assert!(elsewhere.allowed_for("FILES.example.org").is_ok());
        let here = Base::parse("http://127.0.0.1:9100/ac-overlay").expect("a base");
        assert!(here.allowed_for("play.example.org").is_ok());
        let secure = Base::parse("https://files.example.org/overlay").expect("a base");
        assert!(secure.allowed_for("play.example.org").is_ok());
    }

    #[test]
    fn an_address_that_is_more_than_a_base_is_refused() {
        for (url, why) in [
            ("ftp://example.org/overlay", AddressError::Scheme),
            ("example.org/overlay", AddressError::Scheme),
            ("https://user@example.org/overlay", AddressError::Host),
            ("https://[::1]/overlay", AddressError::Host),
            ("https:///overlay", AddressError::Host),
            ("https://example.org:0/overlay", AddressError::Port),
            ("https://example.org:99999/overlay", AddressError::Port),
            ("https://example.org:+80/overlay", AddressError::Port),
            ("https://example.org/overlay?x=1", AddressError::Path),
            ("https://example.org/overlay#x", AddressError::Path),
            ("https://example.org/a/../b", AddressError::Path),
            ("https://example.org/a b", AddressError::Path),
        ] {
            assert_eq!(Base::parse(url), Err(why), "{url}");
        }
    }
}
