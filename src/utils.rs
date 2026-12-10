use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

pub fn format_ts(ts: u64) -> String {
    let secs = ts % 86400;
    let days = (ts / 86400) as i64;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, mo, d, h, m)
}

pub fn normalize(cwd: &str, path: &str) -> String {
    let full = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("{}{}", cwd, path)
    };
    let mut parts: Vec<&str> = Vec::new();
    for p in full.split('/') {
        match p {
            "" | "." => {}
            ".." => { parts.pop(); }
            _ => parts.push(p),
        }
    }
    format!("/{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_ts_epoch() {
        assert_eq!(format_ts(0), "1970-01-01 00:00");
    }

    #[test]
    fn test_format_ts_known_date() {
        // 2024-01-01 00:00:00 UTC = 1704067200
        assert_eq!(format_ts(1704067200), "2024-01-01 00:00");
    }

    #[test]
    fn test_format_ts_with_time() {
        // 2024-01-01 12:30:00 UTC = 1704067200 + 12*3600 + 30*60
        assert_eq!(format_ts(1704067200 + 45000), "2024-01-01 12:30");
    }

    #[test]
    fn test_normalize_absolute() {
        assert_eq!(normalize("/", "/foo/bar.txt"), "/foo/bar.txt");
    }

    #[test]
    fn test_normalize_relative() {
        assert_eq!(normalize("/dir/", "file.txt"), "/dir/file.txt");
    }

    #[test]
    fn test_normalize_dotdot() {
        assert_eq!(normalize("/a/b/", "../file.txt"), "/a/file.txt");
    }

    #[test]
    fn test_normalize_root_dotdot() {
        assert_eq!(normalize("/", ".."), "/");
    }

    #[test]
    fn test_normalize_dot() {
        assert_eq!(normalize("/dir/", "./file.txt"), "/dir/file.txt");
    }

    #[test]
    fn test_normalize_nested_relative() {
        assert_eq!(normalize("/", "a/b/c.txt"), "/a/b/c.txt");
    }
}
