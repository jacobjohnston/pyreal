//! Claude for Buff Others' AI answers on the desktop: the owner's key in the system keychain (the
//! login Keychain on macOS, Credential Manager on Windows, the Secret Service on Linux) and HTTPS
//! to the Claude API with it. The plugin host's courier ([`pyreal_plugin_host::automation::claude`])
//! uses both; the key goes nowhere else.

use pyreal_automation::ai::HttpReply;
use pyreal_plugin_host::automation::claude::{
    KeyStore, Secret, Transport, API_VERSION, MESSAGES_URL, MODELS_URL, WAIT_SECS,
};

/// The keychain entry's service and account.
pub const KEYCHAIN_SERVICE: &str = "Pyreal Claude API key";
pub const KEYCHAIN_ACCOUNT: &str = "api.anthropic.com";
/// The most of a response read.
const MOST_BYTES: u64 = 1 << 20;

/// The owner's key in the system keychain.
#[derive(Debug, Default)]
pub struct KeychainStore;

impl KeychainStore {
    fn entry() -> Result<keyring::Entry, String> {
        keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
            .map_err(|e| format!("The keychain could not be opened: {e}"))
    }
}

impl KeyStore for KeychainStore {
    fn get(&self) -> Result<Option<Secret>, String> {
        match Self::entry()?.get_password() {
            Ok(p) => Ok(Some(Secret::new(&p))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("The keychain could not read the Claude key: {e}")),
        }
    }

    fn set(&mut self, key: &Secret) -> Result<(), String> {
        Self::entry()?
            .set_password(key.expose())
            .map_err(|e| format!("The keychain could not keep the Claude key: {e}"))
    }

    fn delete(&mut self) -> Result<(), String> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("The keychain could not delete the Claude key: {e}")),
        }
    }
}

/// HTTPS to the Claude API with the key in its header. Only the API's own addresses are ever
/// asked, and no redirect is followed, so the key can't be carried anywhere else.
#[derive(Debug)]
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqTransport {
    #[must_use]
    pub fn new() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(concat!("Pyreal/", env!("CARGO_PKG_VERSION")))
            .timeout_global(Some(std::time::Duration::from_secs(WAIT_SECS)))
            .http_status_as_error(false)
            .max_redirects(0)
            .https_only(true)
            .build()
            .into();
        Self { agent }
    }

    fn read(mut r: ureq::http::Response<ureq::Body>) -> Result<HttpReply, String> {
        let status = r.status().as_u16();
        let retry_after = r
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = r
            .body_mut()
            .with_config()
            .limit(MOST_BYTES)
            .read_to_string()
            .map_err(|e| format!("the Claude API's answer could not be read: {e}"))?;
        Ok(HttpReply {
            status,
            retry_after,
            body,
        })
    }
}

impl Transport for UreqTransport {
    fn post_messages(&self, key: &Secret, body: &str) -> Result<HttpReply, String> {
        let r = self
            .agent
            .post(MESSAGES_URL)
            .header("content-type", "application/json")
            .header("x-api-key", key.expose())
            .header("anthropic-version", API_VERSION)
            .send(body)
            .map_err(|e| format!("could not reach the Claude API: {e}"))?;
        Self::read(r)
    }

    fn get_model(&self, key: &Secret, model: &str) -> Result<HttpReply, String> {
        let r = self
            .agent
            .get(&format!("{MODELS_URL}{model}"))
            .header("x-api-key", key.expose())
            .header("anthropic-version", API_VERSION)
            .call()
            .map_err(|e| format!("could not reach the Claude API: {e}"))?;
        Self::read(r)
    }
}

/// The courier for the desktop: the keychain and the API.
#[must_use]
pub fn courier() -> pyreal_plugin_host::automation::claude::Courier {
    pyreal_plugin_host::automation::claude::Courier::new(
        Box::new(KeychainStore),
        std::sync::Arc::new(UreqTransport::new()),
    )
}
