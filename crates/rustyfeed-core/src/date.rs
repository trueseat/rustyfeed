//! Feed date parsing without a date library. Handles the shapes
//! FeedParser.java handled: ISO 8601 with offset/Z/fraction,
//! RFC 822 (RSS pubDate), and naive `yyyy-MM-dd HH:mm:ss`
//! interpreted in the device-local offset (Wykop API dates),
//! which the caller supplies in minutes east of UTC.

/// Epoch millis, or 0 when unparseable.
pub fn parse_date(text: &str, local_offset_minutes: i32) -> i64 {
    let s = text.trim();
    if s.is_empty() {
        return 0;
    }
    if let Some(ms) = parse_iso(s, local_offset_minutes) {
        return ms;
    }
    if let Some(ms) = parse_rfc822(s) {
        return ms;
    }
    0
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    // Howard Hinnant's algorithm.
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn to_millis(
    y: i64,
    mo: u32,
    d: u32,
    h: u32,
    mi: u32,
    sec: u32,
    ms: u32,
    offset_min: i32,
) -> Option<i64> {
    if !(1..=12).contains(&mo) || d == 0 || d > 31 || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let days = days_from_civil(y, mo, d);
    let secs =
        days * 86_400 + h as i64 * 3600 + mi as i64 * 60 + sec as i64 - offset_min as i64 * 60;
    Some(secs * 1000 + ms as i64)
}

fn digits(s: &str, start: usize, len: usize) -> Option<u32> {
    let part = s.get(start..start + len)?;
    if part.bytes().all(|b| b.is_ascii_digit()) {
        part.parse().ok()
    } else {
        None
    }
}

fn parse_iso(s: &str, local_offset_minutes: i32) -> Option<i64> {
    // yyyy-MM-dd[ T]HH:mm:ss[.fff][Z|±HH:MM|±HHMM|±HH]
    let bytes = s.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if bytes[10] != b'T' && bytes[10] != b' ' {
        return None;
    }
    let year = digits(s, 0, 4)? as i64;
    let month = digits(s, 5, 2)?;
    let day = digits(s, 8, 2)?;
    let hour = digits(s, 11, 2)?;
    if bytes[13] != b':' {
        return None;
    }
    let minute = digits(s, 14, 2)?;
    if bytes[16] != b':' {
        return None;
    }
    let second = digits(s, 17, 2)?;
    let mut idx = 19;
    let mut ms = 0u32;
    if idx < bytes.len() && bytes[idx] == b'.' {
        let start = idx + 1;
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let frac = &s[start..end];
        if frac.is_empty() {
            return None;
        }
        let mut padded = frac.to_string();
        while padded.len() < 3 {
            padded.push('0');
        }
        ms = padded[..3].parse().ok()?;
        idx = end;
    }
    let rest = s[idx..].trim();
    let offset = if rest.is_empty() {
        // Naive local datetime (Wykop API).
        local_offset_minutes
    } else if rest == "Z" || rest == "z" {
        0
    } else {
        parse_offset(rest)?
    };
    to_millis(year, month, day, hour, minute, second, ms, offset)
}

fn parse_offset(rest: &str) -> Option<i32> {
    let (sign, body) = match rest.strip_prefix('+') {
        Some(b) => (1, b),
        None => (-1, rest.strip_prefix('-')?),
    };
    let body = body.replace(':', "");
    if body.len() == 2 {
        Some(sign * body.parse::<i32>().ok()? * 60)
    } else if body.len() == 4 {
        let h: i32 = body[..2].parse().ok()?;
        let m: i32 = body[2..].parse().ok()?;
        Some(sign * (h * 60 + m))
    } else {
        None
    }
}

fn month_number(name: &str) -> Option<u32> {
    Some(match name {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    })
}

fn parse_rfc822(s: &str) -> Option<i64> {
    // [EEE, ]dd MMM yyyy HH:mm[:ss] zone
    let s = match s.find(", ") {
        Some(i) if i <= 4 => &s[i + 2..],
        _ => s,
    };
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let day: u32 = parts[0].parse().ok()?;
    let month = month_number(parts[1])?;
    let year: i64 = parts[2].parse().ok()?;
    let time: Vec<&str> = parts[3].split(':').collect();
    if time.len() < 2 {
        return None;
    }
    let hour: u32 = time[0].parse().ok()?;
    let minute: u32 = time[1].parse().ok()?;
    let second: u32 = if time.len() > 2 {
        time[2].parse().ok()?
    } else {
        0
    };
    let zone = parts[4];
    let offset = match zone {
        "Z" | "UT" | "UTC" | "GMT" | "z" => 0,
        "EST" => -5 * 60,
        "EDT" => -4 * 60,
        "CST" => -6 * 60,
        "CDT" => -5 * 60,
        "MST" => -7 * 60,
        "MDT" => -6 * 60,
        "PST" => -8 * 60,
        "PDT" => -7 * 60,
        "CET" => 60,
        "CEST" => 120,
        other => parse_offset(other)?,
    };
    to_millis(year, month, day, hour, minute, second, 0, offset)
}
