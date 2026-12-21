//! The system log as socklog keeps it (/var/log/socklog/<facility>/: `current` and the rotated `@….s` files, each line
//! "2026-12-13T14:23:30.91801 daemon.notice: …", time in UTC by `svlogd -ttt`). Readable by the group socklog, which
//! Filigrane gives to its user; unreadable, it gives nothing. Read-only, only the files of the last days, and kept for a
//! minute: the window checks every few seconds.
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

pub const ROOT: &str = "/var/log/socklog";
/// How long an answer is kept
const KEEP: i64 = 60;

/// A cached answer: when it was made, the `since` it was made for, and the lines
type Answer = (i64, i64, Vec<(i64, String)>);

/// The lines of `facility` since `since` (Unix time) that contain `needle`, oldest first, with their time
pub fn lines(facility: &str, needle: &str, since: i64, now: i64) -> Vec<(i64, String)> {
    static CACHE: Mutex<Option<HashMap<String, Answer>>> = Mutex::new(None);
    let key = format!("{facility}\t{needle}");
    let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let map = cache.get_or_insert_with(HashMap::new);
    if let Some((at, s, v)) = map.get(&key)
        && now - at < KEEP
        && *s <= since
    {
        return v.iter().filter(|(t, _)| *t >= since).cloned().collect();
    }
    let v = read(&Path::new(ROOT).join(facility), needle, since);
    map.insert(key, (now, since, v.clone()));
    v
}

fn read(dir: &Path, needle: &str, since: i64) -> Vec<(i64, String)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            (n == "current" || (n.starts_with('@') && n.ends_with(".s")))
                && e.metadata().ok().and_then(|m| m.modified().ok()).is_some_and(|m| {
                    m.duration_since(std::time::UNIX_EPOCH)
                        .map_or(true, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX) >= since)
                })
        })
        .map(|e| e.path())
        .collect();
    // TAI64N names sort by time; `current` is the newest
    files.sort_by_key(|p| (p.file_name().is_some_and(|n| n == "current"), p.clone()));
    let mut out = Vec::new();
    for f in files {
        let Ok(bytes) = fs::read(&f) else { continue };
        out.extend(parse(&String::from_utf8_lossy(&bytes), needle, since));
    }
    out
}

/// The lines of one file that contain `needle`, from `since`
pub fn parse(text: &str, needle: &str, since: i64) -> Vec<(i64, String)> {
    text.lines()
        .filter(|l| l.contains(needle))
        .filter_map(|l| Some((utc(l)?, l.to_string())))
        .filter(|(t, _)| *t >= since)
        .collect()
}

/// "2026-12-13T14:23:30.91801 …" in UTC; before 2000 (a clock not yet set at boot) is no time
// the fields of a date: year, month, day, hour, minute, second
#[allow(clippy::many_single_char_names)]
pub fn utc(line: &str) -> Option<i64> {
    let b = line.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| line.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    if y < 2000 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s)
}

/// Days since 1970-01-01 of a date of the proleptic Gregorian calendar (Howard Hinnant's algorithm)
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_utc_and_a_clock_not_set_is_no_time() {
        assert_eq!(utc("1970-01-01T00:00:10.00000 x"), None);
        assert_eq!(utc("2026-12-13T14:23:30.91801 daemon.notice: iwd: x"), Some(1_797_171_810));
        assert_eq!(utc("2000-03-01T00:00:00.0 x"), Some(951_868_800));
        assert_eq!(utc("garbage"), None);
        let text = "2026-12-13T14:23:30.1 iwd: a\n2026-12-13T14:23:31.1 bluetoothd: b\n2026-12-12T00:00:00.0 iwd: old\n";
        let v = parse(text, "iwd:", 1_797_100_000);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, 1_797_171_810);
    }
}
