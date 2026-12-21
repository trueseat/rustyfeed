package dev.rustyhome.feed;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;

/** OPML import/export for generic feed URLs. Pure Java. */
public final class Opml {
    private Opml() {}

    public static List<String> parse(String opml) {
        LinkedHashSet<String> out = new LinkedHashSet<>();
        if (opml == null) return new ArrayList<>();
        FeedParser.Pull pull = new FeedParser.Pull(opml);
        FeedParser.Pull.Event ev;
        while ((ev = pull.next()) != null) {
            if (ev.type == FeedParser.Pull.START && ev.name.equals("outline")) {
                String url = ev.attrs.get("xmlurl");
                if (url != null && url.trim().startsWith("https://")) out.add(url.trim());
            }
        }
        return new ArrayList<>(out);
    }

    public static String generate(List<String> urls, String title) {
        StringBuilder out = new StringBuilder();
        out.append("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.append("<opml version=\"2.0\"><head><title>")
           .append(escape(title)).append("</title></head><body>\n");
        for (String url : urls) {
            String label = FeedSource.hostLabel(url);
            out.append("  <outline text=\"").append(escape(label))
               .append("\" title=\"").append(escape(label))
               .append("\" type=\"rss\" xmlUrl=\"").append(escape(url))
               .append("\"/>\n");
        }
        out.append("</body></opml>\n");
        return out.toString();
    }

    private static String escape(String s) {
        return s.replace("&", "&amp;").replace("<", "&lt;")
                .replace(">", "&gt;").replace("\"", "&quot;");
    }
}
