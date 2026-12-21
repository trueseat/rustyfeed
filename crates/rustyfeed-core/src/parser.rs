//! RSS 2.0 + Atom + JSON Feed parser. Port of FeedParser.java
//! with the same tolerances and XXE safety: DTDs skipped, only
//! predefined + numeric entities expanded, HTML error pages
//! rejected instead of becoming empty feeds.

use crate::date::parse_date;
use crate::json::{self, Json};
use crate::model::{Category, FeedItem};
use std::collections::HashMap;

const MAX_ITEMS_PER_FEED: usize = 200;
const MAX_TITLE_CHARS: usize = 300;
const MAX_SUMMARY_CHARS: usize = 500;

pub fn parse(
    bytes: &[u8],
    source_label: &str,
    local_offset_minutes: i32,
) -> Result<Vec<FeedItem>, String> {
    let xml = String::from_utf8_lossy(bytes).into_owned();
    parse_str(&xml, source_label, local_offset_minutes)
}

pub fn parse_str(
    xml: &str,
    source_label: &str,
    local_offset_minutes: i32,
) -> Result<Vec<FeedItem>, String> {
    let trimmed = xml.trim();
    if trimmed.is_empty() {
        return Err("empty document".into());
    }
    if trimmed.starts_with('{') {
        return parse_json_feed(trimmed, source_label, local_offset_minutes);
    }
    let mut pull = Pull::new(xml);
    let mut items = Vec::new();
    let mut saw_feed_root = false;
    let mut fields: Option<HashMap<String, String>> = None;
    let mut category_term: Option<String> = None;
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut text_element: Option<String> = None;

    while let Some(ev) = pull.next() {
        match ev {
            Event::Start { name, attrs } => {
                if matches!(name.as_str(), "rss" | "feed" | "channel" | "rdf") {
                    saw_feed_root = true;
                }
                if fields.is_none() && (name == "item" || name == "entry") {
                    fields = Some(HashMap::new());
                    category_term = None;
                } else if fields.is_some() {
                    if name == "link" {
                        if let Some(href) = attrs.get("href") {
                            let rel = attrs.get("rel");
                            if rel.is_none() || rel.map(|r| r.as_str()) == Some("alternate") {
                                fields
                                    .as_mut()
                                    .unwrap()
                                    .insert("link".into(), href.trim().into());
                            }
                        }
                    } else if name == "category" {
                        if let Some(term) = attrs.get("term") {
                            if category_term.is_none() {
                                category_term = Some(term.trim().to_string());
                            }
                        }
                    }
                }
                stack.push(name.clone());
                text_element = Some(name);
                text.clear();
            }
            Event::Text(t) => {
                if text_element.is_some() {
                    text.push_str(&t);
                }
            }
            Event::End { name } => {
                if let Some(idx) = stack.iter().rposition(|n| *n == name) {
                    stack.truncate(idx);
                }
                if let Some(f) = fields.as_mut() {
                    if text_element.as_deref() == Some(name.as_str()) {
                        let value = text.trim().to_string();
                        if !value.is_empty() {
                            f.entry(name.clone()).or_insert(value);
                        }
                    }
                }
                if fields.is_some() && (name == "item" || name == "entry") {
                    let f = fields.take().unwrap();
                    if let Some(item) = build_item(
                        &f,
                        category_term.as_deref(),
                        source_label,
                        local_offset_minutes,
                    ) {
                        items.push(item);
                    }
                    category_term = None;
                    if items.len() >= MAX_ITEMS_PER_FEED {
                        break;
                    }
                }
                text_element = stack.last().cloned();
                text.clear();
            }
        }
    }
    if !saw_feed_root {
        return Err("not an RSS/Atom document".into());
    }
    Ok(items)
}

fn first<'a>(f: &'a HashMap<String, String>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .filter_map(|k| f.get(*k))
        .find(|v| !v.trim().is_empty())
        .map(|v| v.as_str())
}

pub fn truncate_pub(s: &str, max: usize) -> String {
    truncate_chars(s, max)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let cut: String = s.chars().take(max).collect();
        format!("{}…", cut.trim())
    } else {
        s.to_string()
    }
}

fn build_item(
    f: &HashMap<String, String>,
    category_term: Option<&str>,
    source_label: &str,
    local_offset_minutes: i32,
) -> Option<FeedItem> {
    let title = truncate_chars(
        &clean_text(first(f, &["title"]).unwrap_or("")),
        MAX_TITLE_CHARS,
    );
    let link = first(f, &["link"])?.trim().to_string();
    if title.is_empty() || !(link.starts_with("https://") || link.starts_with("http://")) {
        return None;
    }
    let id = first(f, &["guid", "id"]).unwrap_or("").trim().to_string();
    let published = parse_date(
        first(f, &["pubdate", "published", "updated", "date"]).unwrap_or(""),
        local_offset_minutes,
    );
    let raw_summary = first(f, &["description", "summary", "content", "encoded"]);
    let summary = truncate_chars(&clean_text(raw_summary.unwrap_or("")), MAX_SUMMARY_CHARS);
    let image = extract_image(raw_summary.unwrap_or(""));
    let author = clean_text(first(f, &["creator", "author", "name"]).unwrap_or(""));
    let mut tags: Vec<String> = Vec::new();
    if let Some(cat) = first(f, &["category"]) {
        for t in cat.split(|c: char| c == ',' || c.is_whitespace()) {
            let tag = t.trim().to_lowercase();
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }
    if let Some(term) = category_term {
        if !term.is_empty() && !tags.contains(&term.to_lowercase()) {
            tags.push(term.to_lowercase());
        }
    }
    let source = if source_label.is_empty() {
        category_term
            .filter(|t| !t.is_empty())
            .map(|t| format!("r/{t}"))
            .unwrap_or_default()
    } else if source_label == "Reddit" {
        category_term
            .filter(|t| !t.is_empty())
            .map(|t| format!("r/{t}"))
            .unwrap_or_else(|| source_label.to_string())
    } else {
        source_label.to_string()
    };
    Some(FeedItem {
        id,
        title,
        link,
        source,
        summary,
        published_millis: published,
        category: Category::Custom,
        author,
        tags,
        score: 0,
        image_url: image,
    })
}

/// Strip HTML markup, unescape entities, collapse whitespace.
pub fn clean_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for c in raw.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let unescaped = unescape_entities(&out);
    unescaped.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn unescape_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let mut replaced = false;
        if let Some(semi) = tail.find(';') {
            if semi <= 10 {
                if let Some(value) = entity_value(&tail[1..semi]) {
                    out.push_str(&value);
                    rest = &tail[semi + 1..];
                    replaced = true;
                }
            }
        }
        if !replaced {
            out.push('&');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn entity_value(ent: &str) -> Option<String> {
    Some(match ent {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        "nbsp" => " ".into(),
        _ => {
            let code = if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X"))
            {
                u32::from_str_radix(hex, 16).ok()?
            } else if let Some(dec) = ent.strip_prefix('#') {
                dec.parse().ok()?
            } else {
                return None;
            };
            if code == 0 || code > 0x10FFFF {
                return None;
            }
            char::from_u32(code)?.to_string()
        }
    })
}

pub fn extract_image(html: &str) -> String {
    let lower = html.to_lowercase();
    let Some(img) = lower.find("<img") else {
        return String::new();
    };
    let Some(src_rel) = lower[img..].find("src=") else {
        return String::new();
    };
    let q = img + src_rel + 4;
    let bytes = html.as_bytes();
    if q >= bytes.len() {
        return String::new();
    }
    let quote = bytes[q] as char;
    if quote == '"' || quote == '\'' {
        if let Some(end_rel) = html[q + 1..].find(quote) {
            let url = unescape_entities(html[q + 1..q + 1 + end_rel].trim());
            return if url.starts_with("https://") {
                url
            } else {
                String::new()
            };
        }
    }
    String::new()
}

/// JSON Feed 1.x.
fn parse_json_feed(
    json_text: &str,
    source_label: &str,
    local_offset_minutes: i32,
) -> Result<Vec<FeedItem>, String> {
    let root = json::parse(json_text);
    let map = root.as_map().ok_or("not a JSON Feed document")?;
    let items = map
        .get("items")
        .and_then(|v| v.as_list())
        .ok_or("JSON Feed has no items")?;
    let feed_title = map.get("title").map(|v| v.as_string()).unwrap_or_default();
    let label = if source_label.is_empty() {
        feed_title
    } else {
        source_label.to_string()
    };
    let get = |it: &Json, key: &str| it.get(key).map(|v| v.as_string()).unwrap_or_default();
    let mut out = Vec::new();
    for it in items {
        if it.as_map().is_none() {
            continue;
        }
        let mut title = clean_text(&get(it, "title"));
        let mut link = get(it, "url");
        if link.is_empty() {
            link = get(it, "external_url");
        }
        if title.is_empty() {
            title = truncate_chars(&clean_text(&get(it, "content_text")), 120);
        }
        if title.is_empty() || !(link.starts_with("https://") || link.starts_with("http://")) {
            continue;
        }
        let summary_raw = [
            get(it, "summary"),
            get(it, "content_text"),
            get(it, "content_html"),
        ]
        .into_iter()
        .find(|v| !v.trim().is_empty())
        .unwrap_or_default();
        let summary = truncate_chars(&clean_text(&summary_raw), MAX_SUMMARY_CHARS);
        let date_raw = [get(it, "date_published"), get(it, "date_modified")]
            .into_iter()
            .find(|v| !v.trim().is_empty())
            .unwrap_or_default();
        let published = parse_date(&date_raw, local_offset_minutes);
        let mut tags = Vec::new();
        if let Some(raw_tags) = it.get("tags").and_then(|v| v.as_list()) {
            for t in raw_tags {
                tags.push(t.as_string().to_lowercase());
            }
        }
        let author = it
            .get("author")
            .and_then(|a| a.get("name"))
            .map(|v| v.as_string())
            .unwrap_or_default();
        out.push(FeedItem {
            id: get(it, "id"),
            title,
            link,
            source: label.clone(),
            summary,
            published_millis: published,
            category: Category::Custom,
            author,
            tags,
            score: 0,
            image_url: get(it, "image"),
        });
        if out.len() >= MAX_ITEMS_PER_FEED {
            break;
        }
    }
    Ok(out)
}

/// Minimal XML pull tokenizer (port of FeedParser.Pull).
pub enum Event {
    Start {
        name: String,
        attrs: HashMap<String, String>,
    },
    Text(String),
    End {
        name: String,
    },
}

pub struct Pull<'a> {
    xml: &'a str,
    pos: usize,
    pending_end: Option<Event>,
}

impl<'a> Pull<'a> {
    pub fn new(xml: &'a str) -> Self {
        Pull {
            xml,
            pos: 0,
            pending_end: None,
        }
    }

    pub fn next(&mut self) -> Option<Event> {
        if let Some(e) = self.pending_end.take() {
            return Some(e);
        }
        while self.pos < self.xml.len() {
            let rest = &self.xml[self.pos..];
            let Some(lt_rel) = rest.find('<') else {
                self.pos = self.xml.len();
                if rest.trim().is_empty() {
                    return None;
                }
                return Some(Event::Text(unescape_entities(rest)));
            };
            if lt_rel > 0 {
                let chunk = &rest[..lt_rel];
                self.pos += lt_rel;
                if !chunk.trim().is_empty() || chunk.contains('&') {
                    return Some(Event::Text(unescape_entities(chunk)));
                }
                continue;
            }
            if rest.starts_with("<!--") {
                self.pos += rest.find("-->").map(|i| i + 3).unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("<![CDATA[") {
                let chunk = match rest[9..].find("]]>") {
                    Some(end) => {
                        let chunk = rest[9..9 + end].to_string();
                        self.pos += 9 + end + 3;
                        chunk
                    }
                    None => {
                        let chunk = rest[9..].to_string();
                        self.pos = self.xml.len();
                        chunk
                    }
                };
                return Some(Event::Text(chunk));
            }
            if rest.starts_with("<?") {
                self.pos += rest.find("?>").map(|i| i + 2).unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("<!") {
                // DOCTYPE and friends: skip, never expand.
                self.pos += rest.find('>').map(|i| i + 1).unwrap_or(rest.len());
                continue;
            }
            let gt = find_tag_end(rest)?;
            let inside = rest[1..gt].to_string();
            self.pos += gt + 1;
            return Some(self.tag_event(&inside));
        }
        None
    }

    fn tag_event(&mut self, inside: &str) -> Event {
        let s = inside.trim();
        if let Some(rest) = s.strip_prefix('/') {
            return Event::End {
                name: local_name(rest.trim()),
            };
        }
        let (s, self_closing) = match s.strip_suffix('/') {
            Some(stripped) => (stripped.trim(), true),
            None => (s, false),
        };
        let split = s.find(char::is_whitespace);
        let raw_name = split.map(|i| &s[..i]).unwrap_or(s);
        let name = local_name(raw_name);
        let attrs = split.map(|i| parse_attrs(&s[i + 1..])).unwrap_or_default();
        if self_closing {
            self.pending_end = Some(Event::End { name: name.clone() });
        }
        Event::Start { name, attrs }
    }
}

fn find_tag_end(rest: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in rest.char_indices().skip(1) {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' => quote = Some(c),
                '>' => return Some(i),
                _ => {}
            },
        }
    }
    None
}

fn local_name(raw: &str) -> String {
    let name = raw.trim();
    let name = name.split(':').last().unwrap_or(name);
    let name = name.split(char::is_whitespace).next().unwrap_or(name);
    name.to_lowercase()
}

fn parse_attrs(s: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let Some(eq_rel) = chars[i..].iter().position(|c| *c == '=') else {
            break;
        };
        let eq = i + eq_rel;
        let name: String = chars[i..eq].iter().collect();
        let name = local_name(&name);
        i = eq + 1;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let quote = chars[i];
        let value: String = if quote == '"' || quote == '\'' {
            let start = i + 1;
            let end = chars[start..]
                .iter()
                .position(|c| *c == quote)
                .map(|p| start + p)
                .unwrap_or(chars.len());
            let v: String = chars[start..end].iter().collect();
            i = (end + 1).min(chars.len());
            v
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            chars[start..i].iter().collect()
        };
        attrs.insert(name, unescape_entities(&value));
    }
    attrs
}
