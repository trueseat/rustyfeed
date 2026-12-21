package dev.rustyhome.feed;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Minimal JSON parser (pure Java): Map/List/String/Double/Boolean/null. */
public final class JsonMini {
    private final String s; private int pos;
    private JsonMini(String s) { this.s = s; }

    public static Object parse(String text) {
        if (text == null) return null;
        JsonMini p = new JsonMini(text);
        p.ws();
        Object v = p.value();
        p.ws();
        return v;
    }

    private void ws() { while (pos < s.length() && Character.isWhitespace(s.charAt(pos))) pos++; }
    private boolean eat(char c) { ws(); if (pos < s.length() && s.charAt(pos) == c) { pos++; return true; } return false; }

    private Object value() {
        ws();
        if (pos >= s.length()) return null;
        char c = s.charAt(pos);
        if (c == '{') return object();
        if (c == '[') return array();
        if (c == '"') return string();
        if (s.startsWith("true", pos)) { pos += 4; return Boolean.TRUE; }
        if (s.startsWith("false", pos)) { pos += 5; return Boolean.FALSE; }
        if (s.startsWith("null", pos)) { pos += 4; return null; }
        return number();
    }

    private Map<String, Object> object() {
        Map<String, Object> out = new LinkedHashMap<>();
        pos++; // {
        if (eat('}')) return out;
        while (pos < s.length()) {
            ws();
            String key = string();
            eat(':');
            out.put(key, value());
            if (eat('}')) break;
            eat(',');
        }
        return out;
    }

    private List<Object> array() {
        List<Object> out = new ArrayList<>();
        pos++; // [
        if (eat(']')) return out;
        while (pos < s.length()) {
            out.add(value());
            if (eat(']')) break;
            eat(',');
        }
        return out;
    }

    private String string() {
        if (pos >= s.length() || s.charAt(pos) != '"') return "";
        pos++;
        StringBuilder out = new StringBuilder();
        while (pos < s.length()) {
            char c = s.charAt(pos++);
            if (c == '"') break;
            if (c == '\\' && pos < s.length()) {
                char e = s.charAt(pos++);
                switch (e) {
                    case 'n': out.append('\n'); break;
                    case 't': out.append('\t'); break;
                    case 'r': out.append('\r'); break;
                    case 'b': out.append('\b'); break;
                    case 'f': out.append('\f'); break;
                    case 'u':
                        if (pos + 4 <= s.length()) {
                            try { out.append((char) Integer.parseInt(s.substring(pos, pos + 4), 16)); }
                            catch (NumberFormatException ignored) {}
                            pos += 4;
                        }
                        break;
                    default: out.append(e);
                }
            } else out.append(c);
        }
        return out.toString();
    }

    private Double number() {
        int start = pos;
        while (pos < s.length() && "-+0123456789.eE".indexOf(s.charAt(pos)) >= 0) pos++;
        try { return Double.parseDouble(s.substring(start, pos)); }
        catch (Exception e) { return 0d; }
    }

    @SuppressWarnings("unchecked")
    public static Map<String, Object> asMap(Object o) {
        return o instanceof Map ? (Map<String, Object>) o : null;
    }
    @SuppressWarnings("unchecked")
    public static List<Object> asList(Object o) {
        return o instanceof List ? (List<Object>) o : null;
    }
    public static String asString(Object o) { return o == null ? "" : String.valueOf(o); }
    public static int asInt(Object o) {
        if (o instanceof Number) return ((Number) o).intValue();
        try { return Integer.parseInt(String.valueOf(o).trim()); } catch (Exception e) { return 0; }
    }
    public static String escape(String s) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') out.append('\\').append(c);
            else if (c == '\n') out.append("\\n");
            else if (c < 0x20) out.append(String.format("\\u%04x", (int) c));
            else out.append(c);
        }
        return out.toString();
    }
}
