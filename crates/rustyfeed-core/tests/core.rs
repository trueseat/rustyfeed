use rustyfeed_core::model::Category;
use rustyfeed_core::ranker::{rank, Options, SourceFilter};
use rustyfeed_core::settings::Settings;
use rustyfeed_core::source::{invalid_entries, parse_list, FeedSource, Kind};
use rustyfeed_core::{merge, opml, parser, wykop, FeedItem};

const REDDIT_ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom"><title>android</title>
<entry><author><name>/u/someone</name></author>
<category term="android" label="r/android"/>
<content type="html">&lt;div&gt;Body &amp;amp; more&lt;/div&gt;</content>
<id>t3_abc123</id>
<link href="https://www.reddit.com/r/android/comments/abc123/title/"/>
<updated>2026-12-20T10:00:00+00:00</updated>
<published>2026-12-20T09:30:00+00:00</published>
<title>First &amp; foremost</title></entry>
<entry><category term="polska"/><id>t3_def456</id>
<link rel="self" href="https://www.reddit.com/r/polska/.rss"/>
<link rel="alternate" href="https://www.reddit.com/r/polska/comments/def456/x/"/>
<published>2026-12-20T11:00:00+00:00</published>
<title>Drugi wpis</title></entry></feed>"#;

const WYKOP_RSS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0"><channel><title>Wykop.pl</title><link>http://wykop.pl</link>
<item><title><![CDATA[Linux Mint 27 wydany!]]></title>
<link>https://wykop.pl/link/8070279/linux-mint-27-wydany</link>
<guid>https://wykop.pl/link/8070279/linux-mint-27-wydany</guid>
<pubDate>Sun, 20 Dec 2026 14:49:03 +0100</pubDate>
<description><![CDATA[Opis &amp; szczegóły <b>ważne</b>]]></description></item>
<item><title>Bez daty</title><link>https://wykop.pl/link/1/x</link></item>
<item><title>Brak linku</title></item>
</channel></rss>"#;

#[test]
fn atom_reddit_shape() {
    let items = parser::parse_str(REDDIT_ATOM, "Reddit", 60).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "First & foremost");
    assert_eq!(items[0].source, "r/android");
    assert_eq!(items[1].source, "r/polska");
    assert!(items[1].link.contains("/comments/def456/"));
    assert!(items[0].published_millis > 0);
    assert!(items[0].published_millis < items[1].published_millis);
    assert!(items[0].summary.contains("Body & more"));
    assert!(!items[0].summary.contains("<div>"));
}

#[test]
fn rss_wykop_shape() {
    let items = parser::parse_str(WYKOP_RSS, "Wykop", 60).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "Linux Mint 27 wydany!");
    assert_eq!(items[0].source, "Wykop");
    assert!(items[0].published_millis > 0);
    assert!(items[0].summary.contains("Opis & szczegóły ważne"));
    assert_eq!(items[1].published_millis, 0);
}

#[test]
fn rejection_and_tolerance() {
    assert!(parser::parse_str("<html><body>404</body></html>", "Wykop", 60).is_err());
    let truncated = parser::parse_str(
        "<rss><channel><item><title>A</title><link>https://example.com/a</link></item><item><title>cut off",
        "Wykop",
        60,
    )
    .unwrap();
    assert_eq!(truncated.len(), 1);
    let xxe = parser::parse_str(
        r#"<?xml version="1.0"?><!DOCTYPE rss [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><rss><channel><item><title>&xxe;</title><link>https://example.com/x</link></item></channel></rss>"#,
        "Wykop",
        60,
    )
    .unwrap();
    assert_eq!(xxe.len(), 1);
    assert!(xxe[0].title.contains("&xxe;"));
}

#[test]
fn sources_built_in_order() {
    let sources = FeedSource::build(
        true,
        &["android".into(), "polska".into()],
        true,
        &["technologia".into()],
        true,
        &["https://example.com/feed.json".into()],
    );
    assert_eq!(sources.len(), 5);
    assert_eq!(sources[0].url, "https://www.reddit.com/r/android+polska/.rss");
    assert_eq!(sources[1].kind, Kind::WykopMikroblog);
    assert!(sources[2].url.contains("/api/v3/tags/technologia/stream"));
    assert_eq!(sources[3].url, "https://wykop.pl/rss/");
    assert_eq!(sources[4].category, Category::Custom);
    let no_creds = FeedSource::build(true, &["android".into()], true, &["technologia".into()], false, &[]);
    assert_eq!(no_creds.len(), 2);
    assert_eq!(parse_list("r/android, polska\n#nie", true), vec!["android", "polska", "nie"]);
    assert_eq!(invalid_entries("ok bad/name also-ok?", true), vec!["bad/name", "also-ok?"]);
    assert_eq!(parse_list("#Technologia #polska", false), vec!["technologia", "polska"]);
}

#[test]
fn merge_dedupes_and_sorts() {
    let mk = |id: &str, title: &str, link: &str, source: &str, t: i64| FeedItem {
        id: id.into(),
        title: title.into(),
        link: link.into(),
        source: source.into(),
        published_millis: t,
        ..Default::default()
    };
    let merged = merge(vec![
        mk("1", "A", "https://example.com/x?utm_source=rss", "Wykop", 1000),
        mk("2", "A again", "https://example.com/x/", "Reddit", 2000),
        mk("4", "C", "https://example.com/z", "Wykop", 0),
        mk("3", "B", "https://example.com/y", "Wykop", 3000),
    ]);
    assert_eq!(merged.len(), 3);
    assert_eq!(merged[0].title, "B");
    assert_eq!(merged[2].title, "C");
}

#[test]
fn json_feed_and_wykop_api() {
    let items = parser::parse_str(
        r#"{"title":"Blog","items":[{"id":"1","title":"Post","url":"https://example.com/p","date_published":"2026-12-20T10:00:00Z","summary":"S","tags":["Tech"],"image":"https://example.com/i.jpg"}]}"#,
        "example.com",
        60,
    )
    .unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].tags.contains(&"tech".to_string()));
    assert!(items[0].image_url.ends_with("i.jpg"));

    let mikro = wykop::parse_entries(
        r#"{"data":[{"id":42,"content":"Hej #technologia","created_at":"2026-12-20 12:00:00","author":{"username":"ala"},"tags":["technologia"],"votes":{"up":10,"down":1}}]}"#,
        "Wykop mikroblog",
        "",
        60,
    )
    .unwrap();
    assert_eq!(mikro.len(), 1);
    assert_eq!(mikro[0].category, Category::Mikroblog);
    assert_eq!(mikro[0].score, 9);
    assert_eq!(mikro[0].link, "https://wykop.pl/wpis/42");
    assert_eq!(wykop::token_from_auth(r#"{"data":{"token":"abc"}}"#), "abc");
}

#[test]
fn opml_round_trip() {
    let urls = opml::parse(&opml::generate(
        &["https://a.example/feed".into(), "https://b.example/rss".into()],
        "t",
    ));
    assert_eq!(urls.len(), 2);
}

#[test]
fn ranking_window_mikroblog_tags_mute() {
    let now = 1_000_000_000_000i64;
    let mk = |title: &str, link: &str, source: &str, t: i64, cat: Category, tags: Vec<&str>, score: i32| FeedItem {
        title: title.into(),
        link: link.into(),
        source: source.into(),
        published_millis: t,
        category: cat,
        tags: tags.into_iter().map(|s| s.to_string()).collect(),
        score,
        ..Default::default()
    };
    let news = mk("News", "https://example.com/n", "Wykop news", now - 3_600_000, Category::News, vec!["polityka"], 100);
    let mikro = mk("Mirko", "https://wykop.pl/wpis/1", "Wykop mikroblog", now - 3_600_000, Category::Mikroblog, vec!["technologia"], 5);
    let old = mk("Old", "https://example.com/o", "Wykop news", now - 30 * 3_600_000, Category::News, vec![], 0);
    let mut opts = Options { now_millis: now, window_hours: 6, ..Default::default() };
    opts.followed_tags.insert("technologia".into());
    let ranked = rank(&[news.clone(), old, mikro.clone()], &opts);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].title, "Mirko");
    opts.filter = SourceFilter::News;
    assert_eq!(rank(&[news.clone(), mikro.clone()], &opts).len(), 1);
    opts.filter = SourceFilter::All;
    opts.mute_words.push("mirko".into());
    assert_eq!(rank(&[news, mikro], &opts).len(), 1);
}

#[test]
fn settings_dump_round_trip_preserves_java_keys() {
    let mut s = Settings::default();
    s.wykop_app_key = "key\twith\ttabs".into();
    s.wykop_tags_raw = "technologia".into();
    s.window_hours = 12;
    s.source_filter = SourceFilter::Mikroblog;
    s.read_keys.insert("https://example.com/a".into());
    s.saved_keys.insert("https://example.com/b".into());
    let back = Settings::from_dump(&s.to_dump());
    assert_eq!(back, s);
    // A dump as the Java bridge produces from 0.2.x prefs.
    let java_dump = "feed_settings\tsubreddits\ts\trust, polska\n\
        feed_settings\twindow_hours\ti\t2\n\
        feed_state\tsaved\tset\thttps://example.com/x\u{1f}https://example.com/y\n";
    let loaded = Settings::from_dump(java_dump);
    assert_eq!(loaded.subreddits_raw, "rust, polska");
    assert_eq!(loaded.window_hours, 2);
    assert_eq!(loaded.saved_keys.len(), 2);
}

#[test]
fn overlay_bind_status_is_read_from_dump_but_java_owned() {
    // Written by FeedOverlayService (logging-free diagnostic).
    let dump = "feed_state\toverlay_bind_status\ts\tok: bound by dev.rustyhome\n";
    let loaded = Settings::from_dump(dump);
    assert_eq!(loaded.overlay_bind_status, "ok: bound by dev.rustyhome");
    // Not serialized back: a stale engine snapshot must not
    // overwrite a newer bind result in prefs.
    assert!(!loaded.to_dump().contains("overlay_bind_status"));
}

#[test]
fn dates() {
    use rustyfeed_core::date::parse_date;
    // 2026-12-20T10:00:00Z
    assert_eq!(parse_date("2026-12-20T10:00:00+00:00", 60), parse_date("2026-12-20T10:00:00Z", 60));
    assert_eq!(
        parse_date("Sun, 20 Dec 2026 14:49:03 +0100", 60),
        parse_date("2026-12-20T13:49:03Z", 60)
    );
    assert_eq!(
        parse_date("2026-12-20 12:00:00", 60),
        parse_date("2026-12-20T11:00:00Z", 60)
    );
    assert_eq!(parse_date("not a date", 60), 0);
}
