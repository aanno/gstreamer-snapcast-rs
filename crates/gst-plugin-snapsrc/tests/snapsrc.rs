//! Integration tests for the `snapsrc` element.

use gst::prelude::*;
use gst_base::prelude::*;

fn init() {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        gst::init().unwrap();
        gstsnapsrc::plugin_register_static().expect("register snapsrc plugin");
    });
}

#[test]
fn element_has_default_properties() {
    init();
    let src = gst::ElementFactory::make("snapsrc").build().unwrap();
    assert_eq!(src.property::<String>("host"), "127.0.0.1");
    assert_eq!(src.property::<u32>("port"), 1704);
    assert!(src.downcast_ref::<gst_base::BaseSrc>().unwrap().is_live());
    assert_eq!(src.property::<String>("host-id"), "");
    assert_eq!(src.property::<u32>("instance"), 0, "automatic");
    assert!(src.property::<bool>("adjust-sink"));
}

#[test]
fn host_id_is_settable() {
    init();
    let src = gst::ElementFactory::make("snapsrc")
        .property("host-id", "kitchen-pi")
        .build()
        .unwrap();
    assert_eq!(src.property::<String>("host-id"), "kitchen-pi");
}

#[test]
fn the_uri_property_sets_server_stream_and_control_port() {
    init();
    let src = gst::ElementFactory::make("snapsrc").build().unwrap();
    assert_eq!(
        src.property::<String>("uri"),
        "snapcast-tcp://127.0.0.1:1704/",
        "the defaults"
    );
    src.set_property(
        "uri",
        "snapcast-tcp://[::1]:1804/mpd%20kitchen?control=1805",
    );
    assert_eq!(src.property::<String>("host"), "::1");
    assert_eq!(src.property::<u32>("port"), 1804);
    assert_eq!(src.property::<String>("stream"), "mpd kitchen");
    assert_eq!(src.property::<u32>("control-port"), 1805);
    assert_eq!(
        src.property::<String>("uri"),
        "snapcast-tcp://[::1]:1804/mpd%20kitchen?control=1805"
    );
    // Without port and control: the defaults (control 0 = the port + 1).
    src.set_property("uri", "snapcast-tcp://server/radio");
    assert_eq!(src.property::<u32>("port"), 1704);
    assert_eq!(src.property::<u32>("control-port"), 0);
    // An empty host: mDNS.
    src.set_property("uri", "snapcast-tcp:///radio");
    assert_eq!(src.property::<String>("host"), "");
    // The old properties still work, and the uri follows them.
    src.set_property("host", "192.168.1.2");
    assert_eq!(
        src.property::<String>("uri"),
        "snapcast-tcp://192.168.1.2:1704/radio"
    );
}

#[test]
fn a_bad_uri_leaves_the_settings_alone() {
    init();
    let src = gst::ElementFactory::make("snapsrc")
        .property("uri", "snapcast-tcp://server:1804/a")
        .build()
        .unwrap();
    src.set_property("uri", "http://server/a");
    src.set_property("uri", "snapcast-tcp://server:0/a");
    assert_eq!(
        src.property::<String>("uri"),
        "snapcast-tcp://server:1804/a"
    );
}

#[test]
fn the_properties_the_uri_replaces_are_deprecated() {
    init();
    let src = gst::ElementFactory::make("snapsrc").build().unwrap();
    for name in ["host", "port", "stream", "control-port"] {
        let pspec = src.find_property(name).unwrap();
        assert!(
            pspec.flags().contains(gst::glib::ParamFlags::DEPRECATED),
            "{name}"
        );
    }
    let uri = src.find_property("uri").unwrap();
    assert!(!uri.flags().contains(gst::glib::ParamFlags::DEPRECATED));
}
