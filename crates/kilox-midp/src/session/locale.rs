// SPDX-License-Identifier: GPL-3.0-only

use super::SessionError;
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(super) const DEFAULT_LOCALE: &str = "en-US";

pub(super) fn normalize(locale: Option<&str>) -> Result<Option<String>, SessionError> {
    let Some(locale) = locale
        .map(|locale| locale.trim_matches(|ch: char| ch.is_ascii_whitespace()))
        .filter(|locale| !locale.is_empty())
    else {
        return Ok(None);
    };
    let mut parts = locale.split(['-', '_']);
    let is_iso_code = |code: &str| code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic());
    let Some(language) = parts.next().filter(|code| is_iso_code(code)) else {
        return Err(SessionError::InvalidLocale);
    };
    let mut normalized = language.to_ascii_lowercase();
    if let Some(country) = parts.next() {
        if !is_iso_code(country) {
            return Err(SessionError::InvalidLocale);
        }
        normalized.push('-');
        normalized.extend(country.chars().map(|ch| ch.to_ascii_uppercase()));
    }
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(SessionError::InvalidLocale);
        }
        normalized.push('-');
        normalized.push_str(part);
    }
    Ok(Some(normalized))
}
