//! Android: the clipboard inside the client. `set_text` keeps the text and `get_text`
//! gives it back, so a copy and a paste within Pyreal work; reaching Android's own clipboard needs a
//! JNI call to `ClipboardManager` and is left for later.

use std::sync::Mutex;

use super::Error;

static TEXT: Mutex<Option<String>> = Mutex::new(None);

/// Put a string on the in-client clipboard.
pub fn set_text(text: &str) -> Result<(), Error> {
    *TEXT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(text.to_owned());
    Ok(())
}

/// Take the string off the in-client clipboard; `Ok(None)` when nothing was copied.
pub fn get_text() -> Result<Option<String>, Error> {
    Ok(TEXT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone())
}
