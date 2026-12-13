// SPDX-License-Identifier: GPL-3.0-only
use super::{
    parse_http_url, unsupported_member, UrlError, CONTENT_CONNECTION_NAME, HTTP_CONNECTION_NAME,
};

#[allow(unused_imports)]
use crate::profile::extensions::*;
#[test]
fn http_metadata_methods_are_admitted_during_preparation() {
    let archive = crate::archive::PackageArchive::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/midp-http-get-45_3.jar"
    )))
    .unwrap();
    let mut class = archive
        .read("HttpGetProof.class")
        .unwrap()
        .unwrap()
        .into_owned();
    let occurrences = class
        .windows(b"getFile".len())
        .enumerate()
        .filter_map(|(index, bytes)| (bytes == b"getFile").then_some(index))
        .collect::<Vec<_>>();
    assert_eq!(occurrences.len(), 1);
    let name = occurrences[0];
    class[name..name + b"getFile".len()].copy_from_slice(b"getType");

    let roots = [
        (
            b"HttpGetProof".as_slice(),
            b"readBody".as_slice(),
            b"()I".as_slice(),
        ),
        (b"HttpGetProof", b"observer", b"()I"),
    ];
    assert!(crate::profile::IntProgram::prepare_class_bundle_inner(
        [(class.as_slice(), None)].into_iter(),
        &roots,
        &[],
        crate::profile::vm::BundleMode::Session,
        &crate::profile::tests::profile_bundles(),
    )
    .is_ok());
}

#[test]
fn http_metadata_and_property_members_are_accepted() {
    for (owner, name, descriptor) in [
        (
            CONTENT_CONNECTION_NAME,
            b"getType".as_slice(),
            b"()Ljava/lang/String;".as_slice(),
        ),
        (
            HTTP_CONNECTION_NAME,
            b"getHeaderField".as_slice(),
            b"(Ljava/lang/String;)Ljava/lang/String;".as_slice(),
        ),
        (
            HTTP_CONNECTION_NAME,
            b"getRequestProperty".as_slice(),
            b"(Ljava/lang/String;)Ljava/lang/String;".as_slice(),
        ),
        (
            HTTP_CONNECTION_NAME,
            b"getResponseCode".as_slice(),
            b"()I".as_slice(),
        ),
    ] {
        assert_eq!(unsupported_member(owner, name, descriptor), None);
    }
}

#[test]
fn parses_http_url_components_and_removes_fragment_from_request() {
    let parsed = parse_http_url("HTTP://example.test:8080/data?q=1#view").unwrap();
    assert_eq!(parsed.request_url, "HTTP://example.test:8080/data?q=1");
    assert_eq!(parsed.host, "example.test");
    assert_eq!(parsed.port, 8080);
    assert_eq!(parsed.file.as_deref(), Some("/data"));
    assert_eq!(parsed.query.as_deref(), Some("q=1"));
    assert_eq!(parsed.reference.as_deref(), Some("view"));

    let ipv6 = parse_http_url("http://[2001:db8::1]/").unwrap();
    assert_eq!(ipv6.host, "2001:db8::1");
    assert_eq!(ipv6.port, 80);
}

#[test]
fn rejects_ambiguous_or_unsafe_http_url_forms() {
    for url in [
        "http://user@example.test/",
        "http://bad_host.example/",
        "http://[not-ipv6]/",
        "http://example.test/a b",
        "http://example.test/%xz",
        "http://example.test/a\r\nHost:other.test",
    ] {
        assert_eq!(parse_http_url(url), Err(UrlError::Invalid), "{url:?}");
    }
    assert_eq!(
        parse_http_url("file:/private/resource"),
        Err(UrlError::UnsupportedScheme)
    );
    assert_eq!(
        parse_http_url("https://example.test/"),
        Err(UrlError::UnsupportedScheme)
    );
}

#[test]
fn http_headers_encode_update_lookup_and_reject_crlf() {
    use super::headers::{
        decode_headers, find_header_last, header_at, parse_content_length, parse_header_int,
        parse_http_date, update_request_property,
    };

    let raw = update_request_property(None, "X-Test", Some("one")).unwrap();
    let raw = update_request_property(Some(&raw), "x-test", Some("two")).unwrap();
    let raw = update_request_property(Some(&raw), "Accept", Some("*/*")).unwrap();
    assert_eq!(find_header_last(&raw, "X-TEST").as_deref(), Some("two"));
    assert_eq!(
        header_at(&raw, 0),
        Some(("X-Test".to_owned(), "two".to_owned()))
    );
    assert_eq!(
        header_at(&raw, 1),
        Some(("Accept".to_owned(), "*/*".to_owned()))
    );
    assert_eq!(header_at(&raw, 2), None);

    let removed = update_request_property(Some(&raw), "X-TEST", None).unwrap();
    assert_eq!(
        decode_headers(&removed),
        Some(vec![("Accept".to_owned(), "*/*".to_owned())])
    );

    // Header injection / malformed keys must be rejected.
    assert!(update_request_property(None, "", Some("x")).is_none());
    assert!(update_request_property(None, "Bad:Key", Some("x")).is_none());
    assert!(update_request_property(None, "X-A\r\nB", Some("x")).is_none());
    assert!(update_request_property(None, "X-A", Some("v\nnext")).is_none());

    assert_eq!(parse_header_int(" 42 "), Some(42));
    assert_eq!(parse_header_int("nope"), None);
    assert_eq!(parse_content_length("1024"), Some(1024));
    assert_eq!(parse_content_length("-5"), None);

    // RFC 1123, RFC 850, ANSI C asctime all parse to 784_111_777_000 ms.
    let expected = 784_111_777_000i64;
    assert_eq!(
        parse_http_date("Sun, 06 Nov 1994 08:49:37 GMT"),
        Some(expected)
    );
    assert_eq!(
        parse_http_date("Sunday, 06-Nov-94 08:49:37 GMT"),
        Some(expected)
    );
    assert_eq!(parse_http_date("Sun Nov  6 08:49:37 1994"), Some(expected));
    // Leap day valid vs non-leap day invalid.
    assert!(parse_http_date("Tue, 29 Feb 2000 00:00:00 GMT").is_some());
    assert!(parse_http_date("Tue, 29 Feb 2001 00:00:00 GMT").is_none());
    assert_eq!(parse_http_date("invalid"), None);
}
