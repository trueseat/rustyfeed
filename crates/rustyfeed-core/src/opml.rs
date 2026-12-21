//! OPML import/export for generic feed URLs. Port of Opml.java.

use crate::parser::{Event, Pull};
use crate::source::host_label;

pub fn parse(opml: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut pull = Pull::new(opml);
    while let Some(ev) = pull.next() {
        if let Event::Start { name, attrs } = ev {
            if name == "outline" {
                if let Some(url) = attrs.get("xmlurl") {
                    let url = url.trim();
                    if url.starts_with("https://") && !out.iter().any(|u| u == url) {
                        out.push(url.to_string());
                    }
                }
            }
        }
    }
    out
}

pub fn generate(urls: &[String], title: &str) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<opml version=\"2.0\"><head><title>{}</title></head><body>\n",
        escape(title)
    ));
    for url in urls {
        let label = host_label(url);
        out.push_str(&format!(
            "  <outline text=\"{}\" title=\"{}\" type=\"rss\" xmlUrl=\"{}\"/>\n",
            escape(&label),
            escape(&label),
            escape(url)
        ));
    }
    out.push_str("</body></opml>\n");
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
