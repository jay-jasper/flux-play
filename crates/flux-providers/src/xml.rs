//! Reads the XML of feeds, sources and books, which is often not quite right.

use quick_xml::events::Event;
use quick_xml::events::attributes::Attribute;
use quick_xml::{Reader, XmlVersion, escape};

/// A reader that takes a lone `&`, as in `R&D`, for what it is.
pub fn reader(xml: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().allow_dangling_amp = true;
    reader
}

/// The text an event brings. A text with entities comes in several events: `a`, `&amp;`, `b`.
pub fn said(event: &Event) -> Option<String> {
    match event {
        Event::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
        Event::CData(t) => Some(String::from_utf8_lossy(t).into_owned()),
        Event::GeneralRef(r) => {
            let name = String::from_utf8_lossy(r);
            let known = escape::resolve_predefined_entity(&name).map(str::to_string);
            let known = known.or_else(|| r.resolve_char_ref().ok().flatten().map(String::from));
            // Those of HTML are only defined there.
            Some(known.unwrap_or_else(|| if name == "nbsp" { " ".to_string() } else { format!("&{name};") }))
        }
        _ => None,
    }
}

/// The value of an attribute, with its entities read.
pub fn value(attribute: &Attribute) -> Option<String> {
    attribute.normalized_value(XmlVersion::Implicit1_0).ok().map(|v| v.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_with_entities_comes_out_whole() {
        let mut reader = reader("<a>Tom &amp; Jerry &#39;R&D&#x27;&nbsp;&copy;<![CDATA[ &lt;]]></a>");
        let mut all = String::new();
        loop {
            match reader.read_event().unwrap() {
                Event::Eof => break,
                e => all.extend(said(&e)),
            }
        }
        assert_eq!(all, "Tom & Jerry 'R&D' &copy; &lt;");
    }
}
