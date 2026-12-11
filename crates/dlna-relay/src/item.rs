//! Items: whether two URLs name the same item, and the relay's mark in an item's
//! metadata (gmrender's relay's rules, `upnp_relay.c` on its branch `aanno/relay`).

use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use rupnp::http::Uri;

/// The namespace of the relay's mark: `<desc id="relay" nameSpace="…">ID</desc>`.
pub const MARK_NAMESPACE: &str = "urn:gstreamer-snapcast-rs:dlna-relay";

/// Do two URLs name the same item? The same, or the same but for the host. A media
/// server often has several addresses (IPv4, IPv6, a host name), and two control points
/// may pick different ones for the same item (host test 27: BubbleUPnP took dms's IPv6
/// address, YAACC its IPv4 address). Two servers on one LAN with the same port and the
/// same path would count as one; with media servers, that is far-fetched.
pub fn same_item(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (Ok(a), Ok(b)) = (a.parse::<Uri>(), b.parse::<Uri>()) else {
        return false;
    };
    let path = |uri: &Uri| uri.path_and_query().map(|p| p.as_str().to_string());
    let port = |uri: &Uri| {
        uri.port_u16().or(match uri.scheme_str() {
            Some(s) if s.eq_ignore_ascii_case("https") => Some(443),
            Some(s) if s.eq_ignore_ascii_case("http") => Some(80),
            _ => None,
        })
    };
    // Without a path, the host is all that names the item.
    let named = |p: &Option<String>| p.as_deref().is_some_and(|p| !p.is_empty() && p != "/");
    let (path_a, path_b) = (path(&a), path(&b));
    named(&path_a)
        && a.scheme_str()
            .zip(b.scheme_str())
            .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
        && port(&a).is_some()
        && port(&a) == port(&b)
        && path_a == path_b
}

/// `meta` (DIDL-Lite) with the relay's mark `id` as the last child of its `item`:
/// DIDL-Lite allows `desc` for data of other namespaces, and renderers keep the metadata
/// they were sent and hand it back (`GetMediaInfo` `CurrentURIMetaData`). So a restarted
/// relay knows which followers play what it sent them. Unchanged if marked already, if
/// there is no `item`, or if `meta` isn't XML.
pub fn mark(meta: &str, id: &str) -> String {
    if marked_by(meta, id) {
        return meta.to_string();
    }
    insert_mark(meta, id).unwrap_or_else(|| meta.to_string())
}

fn insert_mark(meta: &str, id: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(meta);
    let mut writer = quick_xml::Writer::new(Vec::new());
    let mut marked = false;
    loop {
        let event = reader.read_event().ok()?;
        match &event {
            Event::Eof => break,
            Event::End(end) if !marked && end.local_name().as_ref() == b"item" => {
                let desc = BytesStart::new("desc")
                    .with_attributes([("id", "relay"), ("nameSpace", MARK_NAMESPACE)]);
                writer.write_event(Event::Start(desc)).ok()?;
                writer.write_event(Event::Text(BytesText::new(id))).ok()?;
                writer.write_event(Event::End(BytesEnd::new("desc"))).ok()?;
                marked = true;
            }
            _ => {}
        }
        writer.write_event(event).ok()?;
    }
    marked.then(|| String::from_utf8(writer.into_inner()).ok())?
}

/// Does `meta` carry the mark `id`? Read as XML; a renderer may write it back
/// differently (other quotes, a prefix). Metadata that isn't XML counts as marked if it
/// has the namespace and the id.
pub fn marked_by(meta: &str, id: &str) -> bool {
    if id.is_empty() || !meta.contains(MARK_NAMESPACE) {
        return false;
    }
    match roxmltree::Document::parse(meta) {
        Ok(doc) => doc.descendants().any(|node| {
            node.tag_name().name() == "desc"
                && node.attribute("nameSpace") == Some(MARK_NAMESPACE)
                && node.text().map(str::trim) == Some(id)
        }),
        Err(_) => meta.contains(id),
    }
}

#[cfg(test)]
mod tests {
    use super::{MARK_NAMESPACE, mark, marked_by, same_item};

    #[test]
    fn same_item_under_other_hosts() {
        let v4 = "http://192.168.1.2:1338/res?path=a%2Fb.flac";
        let v6 = "http://[fd0d::1b9f]:1338/res?path=a%2Fb.flac";
        assert!(same_item(v4, v4));
        assert!(same_item(v4, v6));
        assert!(same_item(v4, "HTTP://nas.local:1338/res?path=a%2Fb.flac"));
        assert!(!same_item(
            v4,
            "http://192.168.1.2:1338/res?path=a%2Fc.flac"
        ));
        assert!(!same_item(
            v4,
            "http://192.168.1.2:1339/res?path=a%2Fb.flac"
        ));
        assert!(
            same_item("http://a/x.flac", "http://b:80/x.flac"),
            "port 80"
        );
        assert!(!same_item("http://a/x.flac", "https://a/x.flac"));
        assert!(
            !same_item("http://a/", "http://b/"),
            "no path: the host decides"
        );
        assert!(!same_item("http://a:8000", "http://b:8000"));
        assert!(!same_item("", "http://a/x"));
        assert!(same_item("", ""));
    }

    const DIDL: &str = r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/"><item id="1" parentID="0" restricted="1"><dc:title>A &amp; B</dc:title><res protocolInfo="http-get:*:audio/flac:*">http://h/a.flac</res></item></DIDL-Lite>"#;

    #[test]
    fn the_mark() {
        let marked = mark(DIDL, "uuid:m1");
        assert!(marked_by(&marked, "uuid:m1"));
        assert!(!marked_by(&marked, "uuid:m2"), "another relay's");
        assert!(!marked_by(DIDL, "uuid:m1"));
        assert!(
            marked.ends_with(&format!(
                r#"</res><desc id="relay" nameSpace="{MARK_NAMESPACE}">uuid:m1</desc></item></DIDL-Lite>"#
            )),
            "{marked}"
        );
        assert!(
            marked.contains("<dc:title>A &amp; B</dc:title>"),
            "the rest is kept"
        );
        assert_eq!(mark(&marked, "uuid:m1"), marked, "once");
        // Another relay's mark too: both.
        let both = mark(&marked, "uuid:m2");
        assert!(marked_by(&both, "uuid:m1") && marked_by(&both, "uuid:m2"));
    }

    #[test]
    fn nothing_to_mark() {
        assert_eq!(mark("", "uuid:m1"), "");
        assert_eq!(mark("<DIDL-Lite/>", "uuid:m1"), "<DIDL-Lite/>");
        assert_eq!(mark("not xml <", "uuid:m1"), "not xml <");
    }

    #[test]
    fn a_mark_written_back_differently() {
        let other = format!(
            "<DIDL-Lite xmlns='urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/'><item><desc nameSpace='{MARK_NAMESPACE}' id='relay'> uuid:m1 </desc></item></DIDL-Lite>"
        );
        assert!(marked_by(&other, "uuid:m1"));
        assert!(marked_by(
            &format!("{MARK_NAMESPACE} uuid:m1 <broken"),
            "uuid:m1"
        ));
    }
}
