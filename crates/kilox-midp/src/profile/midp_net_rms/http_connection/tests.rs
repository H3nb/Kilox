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
