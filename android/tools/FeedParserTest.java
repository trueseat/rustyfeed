package dev.rustyhome.feed;

import java.util.Arrays;
import java.util.List;

/**
 * Host test for the feed companion's pure-Java core (FeedParser,
 * FeedSource, FeedItem) — the same source files that ship in the
 * companion APK, compiled and run on a desktop JDK. No test
 * framework: the companion has no dependencies, and this stays out
 * of the Gradle source sets so it never affects the APK build.
 *
 * <p>Run from the repo root:
 * <pre>
 *   javac -d /tmp/rh-feed-test \
 *     android/app/src/main/java/dev/rustyhome/feed/FeedItem.java \
 *     android/app/src/main/java/dev/rustyhome/feed/FeedSource.java \
 *     android/app/src/main/java/dev/rustyhome/feed/FeedParser.java \
 *     android/tools/FeedParserTest.java
 *   java -cp /tmp/rh-feed-test dev.rustyhome.feed.FeedParserTest
 * </pre>
 * Exits non-zero on the first failed check.
 */
public final class FeedParserTest {
    private static int checks;

    private FeedParserTest() {}

    private static void check(boolean condition, String name) {
        checks++;
        if (!condition) {
            System.err.println("FAIL: " + name);
            System.exit(1);
        }
        System.out.println("ok: " + name);
    }

    private static final String REDDIT_ATOM =
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>"
            + "<feed xmlns=\"http://www.w3.org/2005/Atom\">"
            + "<title>android</title>"
            + "<entry>"
            + "<author><name>/u/someone</name></author>"
            + "<category term=\"android\" label=\"r/android\"/>"
            + "<content type=\"html\">&lt;div&gt;Body &amp;amp; more&lt;/div&gt;</content>"
            + "<id>t3_abc123</id>"
            + "<link href=\"https://www.reddit.com/r/android/comments/abc123/title/\"/>"
            + "<updated>2026-12-20T10:00:00+00:00</updated>"
            + "<published>2026-12-20T09:30:00+00:00</published>"
            + "<title>First &amp; foremost</title>"
            + "</entry>"
            + "<entry>"
            + "<category term=\"polska\"/>"
            + "<id>t3_def456</id>"
            + "<link rel=\"self\" href=\"https://www.reddit.com/r/polska/.rss\"/>"
            + "<link rel=\"alternate\" href=\"https://www.reddit.com/r/polska/comments/def456/x/\"/>"
            + "<published>2026-12-20T11:00:00+00:00</published>"
            + "<title>Drugi wpis</title>"
            + "</entry>"
            + "</feed>";

    private static final String WYKOP_RSS =
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>"
            + "<rss version=\"2.0\"><channel>"
            + "<title>Wykop.pl - Strona Główna</title>"
            + "<link>http://wykop.pl</link>"
            + "<item>"
            + "<title><![CDATA[Linux Mint 27 wydany!]]></title>"
            + "<link>https://wykop.pl/link/8070279/linux-mint-27-wydany</link>"
            + "<guid>https://wykop.pl/link/8070279/linux-mint-27-wydany</guid>"
            + "<pubDate>Sun, 20 Dec 2026 14:49:03 +0100</pubDate>"
            + "<description><![CDATA[Opis &amp; szczegóły <b>ważne</b>]]></description>"
            + "</item>"
            + "<item>"
            + "<title>Bez daty</title>"
            + "<link>https://wykop.pl/link/1/x</link>"
            + "</item>"
            + "<item><title>Brak linku</title></item>"
            + "</channel></rss>";

    public static void main(String[] args) throws Exception {
        // --- Atom (Reddit shape) ---
        List<FeedItem> reddit = FeedParser.parse(REDDIT_ATOM, "Reddit");
        check(reddit.size() == 2, "atom: two entries");
        check(reddit.get(0).title.equals("First & foremost"),
                "atom: entity in title expanded");
        check(reddit.get(0).source.equals("r/android"),
                "atom: category term becomes r/<sub> source");
        check(reddit.get(1).source.equals("r/polska"),
                "atom: second category term");
        check(reddit.get(1).link.contains("/comments/def456/"),
                "atom: rel=alternate link wins over rel=self");
        check(reddit.get(0).publishedMillis > 0
                        && reddit.get(0).publishedMillis < reddit.get(1).publishedMillis,
                "atom: published parsed and ordered");
        check(reddit.get(0).summary.contains("Body & more")
                        && !reddit.get(0).summary.contains("<div>"),
                "atom: escaped HTML summary stripped to text");

        // --- RSS 2.0 (Wykop shape) ---
        List<FeedItem> wykop = FeedParser.parse(WYKOP_RSS, "Wykop");
        check(wykop.size() == 2, "rss: linkless item dropped");
        check(wykop.get(0).title.equals("Linux Mint 27 wydany!"),
                "rss: CDATA title");
        check(wykop.get(0).source.equals("Wykop"), "rss: source label kept");
        check(wykop.get(0).publishedMillis > 0, "rss: RFC822 pubDate parsed");
        check(wykop.get(0).summary.contains("Opis & szczegóły ważne"),
                "rss: CDATA summary, tags stripped");
        check(wykop.get(1).publishedMillis == 0, "rss: missing date is 0");

        // --- Rejection / tolerance ---
        boolean rejected = false;
        try {
            FeedParser.parse("<html><body>404</body></html>", "Wykop");
        } catch (FeedParser.FeedParseException e) {
            rejected = true;
        }
        check(rejected, "html error page rejected, not an empty feed");

        List<FeedItem> truncated = FeedParser.parse(
                "<rss><channel><item><title>A</title>"
                        + "<link>https://example.com/a</link></item>"
                        + "<item><title>cut off",
                "Wykop");
        check(truncated.size() == 1, "truncated final item discarded");

        List<FeedItem> xxe = FeedParser.parse(
                "<?xml version=\"1.0\"?>"
                        + "<!DOCTYPE rss [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]>"
                        + "<rss><channel><item><title>&xxe;</title>"
                        + "<link>https://example.com/x</link></item></channel></rss>",
                "Wykop");
        check(xxe.size() == 1 && xxe.get(0).title.contains("&xxe;"),
                "external entity never expanded");

        // --- Sources ---
        List<FeedSource> sources = FeedSource.build(
                true, Arrays.asList("android", "polska"),
                true, Arrays.asList("technologia"));
        check(sources.size() == 3, "sources: reddit + wykop main + wykop tag");
        check(sources.get(0).url.equals(
                        "https://www.reddit.com/r/android+polska/.rss"),
                "sources: subreddits combined into one request");
        check(sources.get(1).url.equals("https://wykop.pl/rss/"),
                "sources: wykop main endpoint");
        check(sources.get(2).url.equals(
                        "https://wykop.pl/tag/technologia/rss/"),
                "sources: wykop tag endpoint");

        check(FeedSource.parseList("r/android, polska\n#nie", true)
                        .equals(Arrays.asList("android", "polska", "nie")),
                "parseList: prefixes stripped");
        check(FeedSource.invalidEntries("ok bad/name also-ok?", true)
                        .equals(Arrays.asList("bad/name", "also-ok?")),
                "parseList: invalid entries reported");
        check(FeedSource.parseList("#Technologia #polska", false)
                        .equals(Arrays.asList("technologia", "polska")),
                "parseList: wykop tags lowercased");

        // --- Merge / dedupe / sort ---
        FeedItem a = new FeedItem("1", "A", "https://example.com/x?utm_source=rss",
                "Wykop", "", 1000);
        FeedItem aDup = new FeedItem("2", "A again", "https://example.com/x/",
                "Reddit", "", 2000);
        FeedItem b = new FeedItem("3", "B", "https://example.com/y",
                "Wykop", "", 3000);
        FeedItem undated = new FeedItem("4", "C", "https://example.com/z",
                "Wykop", "", 0);
        List<FeedItem> merged = FeedSource.merge(
                Arrays.asList(a, aDup, undated, b));
        check(merged.size() == 3, "merge: tracking-param duplicate removed");
        check(merged.get(0).title.equals("B"), "merge: newest first");
        check(merged.get(2).title.equals("C"), "merge: undated last");

        System.out.println("all " + checks + " checks passed");
    }
}
