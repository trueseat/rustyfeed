//! Wykop API v3 response parsing. Port of WykopApi.java.

use crate::date::parse_date;
use crate::json::{self, Json};
use crate::model::{Category, FeedItem};
use crate::parser::{clean_text, truncate_pub};

pub fn auth_body(key: &str, secret: &str) -> String {
    format!(
        "{{\"data\":{{\"key\":\"{}\",\"secret\":\"{}\"}}}}",
        json::escape(key),
        json::escape(secret)
    )
}

pub fn token_from_auth(json_text: &str) -> String {
    json::parse(json_text)
        .get("data")
        .and_then(|d| d.get("token"))
        .map(|v| v.as_string())
        .unwrap_or_default()
}

pub fn error_message(json_text: &str) -> String {
    json::parse(json_text)
        .get("error")
        .and_then(|e| e.get("message"))
        .map(|v| v.as_string())
        .unwrap_or_default()
}

fn get_str(obj: &Json, key: &str) -> String {
    obj.get(key).map(|v| v.as_string()).unwrap_or_default()
}

/// Parse entries/tag-stream data[] into mikroblog/news items.
pub fn parse_entries(
    json_text: &str,
    source_label: &str,
    fallback_tag: &str,
    local_offset_minutes: i32,
) -> Result<Vec<FeedItem>, String> {
    let root = json::parse(json_text);
    if root.as_map().is_none() {
        return Err("bad Wykop JSON".into());
    }
    let Some(data) = root.get("data").and_then(|v| v.as_list()) else {
        let msg = error_message(json_text);
        return Err(if msg.is_empty() {
            "Wykop API returned no data".into()
        } else {
            msg
        });
    };
    let mut out = Vec::new();
    for e in data {
        if e.as_map().is_none() {
            continue;
        }
        let content = clean_text(&get_str(e, "content"));
        let id = e.get("id").map(|v| v.as_int()).unwrap_or(0);
        if id <= 0 {
            continue;
        }
        let is_mikro = !content.is_empty() || e.get("content").is_some();
        let (title, link, summary, category) = if is_mikro {
            let mut title = truncate_pub(&content, 140);
            if title.is_empty() {
                title = "Wpis na mikroblogu".into();
            }
            let summary = if content.chars().count() > 140 {
                content.clone()
            } else {
                String::new()
            };
            (
                title,
                format!("https://wykop.pl/wpis/{id}"),
                summary,
                Category::Mikroblog,
            )
        } else {
            let title = clean_text(&get_str(e, "title"));
            let summary = clean_text(&get_str(e, "description"));
            let slug = get_str(e, "slug");
            let link = format!(
                "https://wykop.pl/link/{id}{}",
                if slug.is_empty() {
                    String::new()
                } else {
                    format!("/{slug}")
                }
            );
            (title, link, summary, Category::News)
        };
        if title.is_empty() {
            continue;
        }
        let summary = truncate_pub(&summary, 500);
        let date_raw = [get_str(e, "created_at"), get_str(e, "published_at")]
            .into_iter()
            .find(|v| !v.trim().is_empty())
            .unwrap_or_default();
        // Wykop dates are Europe/Warsaw local with no offset;
        // interpreted device-local, as the Java build did.
        let published = parse_date(&date_raw, local_offset_minutes);
        let author = e
            .get("author")
            .and_then(|a| a.get("username"))
            .map(|v| v.as_string())
            .unwrap_or_default();
        let mut tags: Vec<String> = Vec::new();
        if let Some(raw_tags) = e.get("tags").and_then(|v| v.as_list()) {
            for t in raw_tags {
                let tag = t.as_string().to_lowercase();
                if !tag.is_empty() && !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        if !fallback_tag.is_empty() && !tags.iter().any(|t| t == fallback_tag) {
            tags.push(fallback_tag.to_string());
        }
        let mut score = e
            .get("votes")
            .map(|v| {
                v.get("up").map(|x| x.as_int()).unwrap_or(0)
                    - v.get("down").map(|x| x.as_int()).unwrap_or(0)
            })
            .unwrap_or(0);
        if score == 0 {
            score = e.get("votes_count").map(|v| v.as_int()).unwrap_or(0);
        }
        let image = e
            .get("media")
            .and_then(|m| m.get("photo"))
            .and_then(|p| p.get("url"))
            .map(|v| v.as_string())
            .unwrap_or_default();
        let label = if is_mikro && !tags.is_empty() && source_label == "Wykop mikroblog" {
            format!("Wykop mikroblog #{}", tags[0])
        } else {
            source_label.to_string()
        };
        out.push(FeedItem {
            id: id.to_string(),
            title,
            link,
            source: label,
            summary,
            published_millis: published,
            category,
            author,
            tags,
            score,
            image_url: if image.starts_with("https://") {
                image
            } else {
                String::new()
            },
        });
    }
    Ok(out)
}
