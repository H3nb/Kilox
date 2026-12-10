// SPDX-License-Identifier: GPL-3.0-only
use std::net::Ipv6Addr;

#[allow(unused_imports)]
use crate::profile::extensions::*;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UrlError {
    UnsupportedScheme,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedUrl {
    pub(super) request_url: String,
    pub(super) host: String,
    pub(super) port: i32,
    pub(super) file: Option<String>,
    pub(super) query: Option<String>,
    pub(super) reference: Option<String>,
}

pub(super) fn parse_http_url(url: &str) -> Result<ParsedUrl, UrlError> {
    if !valid_uri_characters(url) {
        return Err(UrlError::Invalid);
    }
    let (without_fragment, reference) = match url.split_once('#') {
        Some((request, fragment)) if !fragment.contains('#') => {
            (request, Some(fragment.to_owned()))
        }
        Some(_) => return Err(UrlError::Invalid),
        None => (url, None),
    };
    let colon = without_fragment.find(':').ok_or(UrlError::Invalid)?;
    let scheme = &without_fragment[..colon];
    if !scheme.eq_ignore_ascii_case("http") {
        return Err(UrlError::UnsupportedScheme);
    }
    let tail = &without_fragment[colon + 1..];
    let tail = tail.strip_prefix("//").ok_or(UrlError::Invalid)?;
    let request_url = without_fragment.to_owned();
    let rest = tail;
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty()
        || authority.contains('@')
        || authority.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
    {
        return Err(UrlError::Invalid);
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']').ok_or(UrlError::Invalid)?;
        let host = bracketed[..end].to_owned();
        host.parse::<Ipv6Addr>().map_err(|_| UrlError::Invalid)?;
        let suffix = &bracketed[end + 1..];
        let port = if suffix.is_empty() {
            80
        } else {
            parse_port(suffix.strip_prefix(':').ok_or(UrlError::Invalid)?)?
        };
        (host, port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err(UrlError::Invalid);
        }
        (host.to_owned(), parse_port(port)?)
    } else {
        (authority.to_owned(), 80)
    };
    if host.is_empty() {
        return Err(UrlError::Invalid);
    }
    if !authority.starts_with('[') && !valid_dns_host(&host) {
        return Err(UrlError::Invalid);
    }
    let path_query = &rest[authority_end..];
    let path = if path_query.starts_with('/') {
        path_query.split('?').next().unwrap_or(path_query)
    } else {
        ""
    };
    let query = path_query
        .find('?')
        .map(|at| path_query[at + 1..].to_owned());
    Ok(ParsedUrl {
        request_url,
        host,
        port,
        file: (!path.is_empty()).then(|| path.to_owned()),
        query,
        reference,
    })
}

fn valid_uri_characters(url: &str) -> bool {
    let bytes = url.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            if index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit()
            {
                return false;
            }
            index += 3;
            continue;
        }
        if !byte.is_ascii_alphanumeric() && !b"-_.!~*'();/?:@&=+$,#[]".contains(&byte) {
            return false;
        }
        index += 1;
    }
    true
}

fn valid_dns_host(host: &str) -> bool {
    if host.len() > 253 {
        return false;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn parse_port(port: &str) -> Result<i32, UrlError> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(UrlError::Invalid);
    }
    let port = port.parse::<u32>().map_err(|_| UrlError::Invalid)?;
    if !(1..=65_535).contains(&port) {
        return Err(UrlError::Invalid);
    }
    Ok(port as i32)
}
