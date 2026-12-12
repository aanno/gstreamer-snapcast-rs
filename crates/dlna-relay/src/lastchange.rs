//! The `LastChange` state variable of AVTransport (and RenderingControl) events: an XML
//! document of its own, escaped into the event, such as
//!
//! ```xml
//! <Event xmlns="urn:schemas-upnp-org:metadata-1-0/AVT/">
//!   <InstanceID val="0">
//!     <TransportState val="PLAYING"/>
//!     <AVTransportURI val="http://…"/>
//!   </InstanceID>
//! </Event>
//! ```
//!
//! Read with roxmltree, not with a schema: every child of the `InstanceID` becomes name →
//! `val`, whatever its namespace (renderers use `…/AVT/`, `…/AVT_RCS` and others) and
//! whether the official schema knows it (it lacks `AVTransportURIMetaData`;
//! `docs/claude/memory-old-relay-2026-12-12.md`, "Generators tried").

use std::collections::HashMap;

/// The state variables of instance 0 in a `LastChange` value, by local name. Other
/// instances are ignored (renderers have only instance 0 in practice).
pub fn parse(last_change: &str) -> Result<HashMap<String, String>, roxmltree::Error> {
    let doc = roxmltree::Document::parse(last_change)?;
    let vars = doc
        .descendants()
        .find(|node| node.tag_name().name() == "InstanceID" && node.attribute("val") == Some("0"))
        .map(|instance| {
            instance
                .children()
                .filter(roxmltree::Node::is_element)
                .filter_map(|var| {
                    var.attribute("val")
                        .map(|val| (var.tag_name().name().to_string(), val.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(vars)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn gmrender_style() {
        let xml = r#"<Event xmlns="urn:schemas-upnp-org:metadata-1-0/AVT/"><InstanceID val="0"><TransportState val="PLAYING"/><AVTransportURI val="http://h/a.flac?x=1&amp;y=2"/><AVTransportURIMetaData val="&lt;DIDL-Lite xmlns=&quot;urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/&quot;&gt;&lt;/DIDL-Lite&gt;"/></InstanceID></Event>"#;
        let vars = parse(xml).unwrap();
        assert_eq!(vars["TransportState"], "PLAYING");
        assert_eq!(vars["AVTransportURI"], "http://h/a.flac?x=1&y=2");
        assert_eq!(
            vars["AVTransportURIMetaData"],
            r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/"></DIDL-Lite>"#
        );
    }

    #[test]
    fn other_namespaces_and_vendor_variables() {
        let xml = r#"<Event xmlns="urn:schemas-upnp-org:metadata-1-0/AVT_RCS" xmlns:x="urn:vendor"><InstanceID val="0"><TransportState val="STOPPED"/><x:Foo val="1"/><Empty val=""/><NoVal/></InstanceID></Event>"#;
        let vars = parse(xml).unwrap();
        assert_eq!(vars["TransportState"], "STOPPED");
        assert_eq!(vars["Foo"], "1");
        assert_eq!(vars["Empty"], "");
        assert!(!vars.contains_key("NoVal"));
    }

    #[test]
    fn only_instance_0() {
        let xml = r#"<Event><InstanceID val="1"><TransportState val="PAUSED_PLAYBACK"/></InstanceID><InstanceID val="0"><TransportState val="PLAYING"/></InstanceID></Event>"#;
        assert_eq!(parse(xml).unwrap()["TransportState"], "PLAYING");
        assert!(parse("<Event/>").unwrap().is_empty());
    }

    #[test]
    fn broken_xml_is_an_error() {
        assert!(parse("<Event><InstanceID").is_err());
    }
}
