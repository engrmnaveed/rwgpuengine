//! The narrative log (`docs/log/`, a file per week named after its Monday) and
//! the experiment records (`docs/experiments/`): the lists `cargo xtask docs`
//! writes from them, and the check that every log entry is in its week's file,
//! newest first.

use std::path::Path;

/// One entry of the log: `## YYYY-MM-DD — what happened`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub date: String,
    pub title: String,
    /// The file, relative to docs/log/.
    pub file: String,
    pub anchor: String,
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` date (the proleptic Gregorian
/// calendar), or `None` when it is not one.
pub fn days(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (date[..4].parse().ok()?, date[5..7].parse().ok()?, date[8..].parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// 0 for Monday ... 6 for Sunday.
pub fn weekday(date: &str) -> Option<i64> {
    // 1970-01-01 was a Thursday.
    days(date).map(|d| (d + 3).rem_euclid(7))
}

/// The entries of the log, newest first, and what is wrong with the files.
pub fn read_log(root: &Path) -> (Vec<Entry>, Vec<String>) {
    let dir = root.join("docs/log");
    let mut problems = Vec::new();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.retain(|n| n.ends_with(".md") && n != "README.md");
    names.sort();
    names.reverse();
    let mut entries = Vec::new();
    for name in &names {
        let rel = format!("docs/log/{name}");
        let monday = name.trim_end_matches(".md");
        let Some(start) = days(monday).filter(|_| weekday(monday) == Some(0)) else {
            problems.push(format!("{rel}: a log file is named after the Monday of its week (YYYY-MM-DD.md)"));
            continue;
        };
        let text = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let doc = crate::md::parse(&text);
        let ids: Vec<String> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                crate::md::Block::Heading { level: 2, id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        let mut last: Option<i64> = None;
        let mut k = 0;
        for (line_no, line) in text.lines().enumerate() {
            let Some(head) = line.strip_prefix("## ") else { continue };
            let anchor = ids.get(k).cloned().unwrap_or_default();
            k += 1;
            let date = head.get(..10).unwrap_or("");
            let Some(d) = days(date) else {
                problems.push(format!(
                    "{rel}:{}: an entry's heading starts with its date: `## YYYY-MM-DD — what`",
                    line_no + 1
                ));
                continue;
            };
            if d < start || d > start + 6 {
                let dm = d - (d + 3).rem_euclid(7);
                problems.push(format!(
                    "{rel}:{}: an entry of {date} belongs in docs/log/{}.md, the file of its week",
                    line_no + 1,
                    civil(dm)
                ));
            }
            if last.is_some_and(|l| d > l) {
                problems.push(format!("{rel}:{}: entries are newest first", line_no + 1));
            }
            last = Some(d);
            let title = head[10..].trim_start_matches([' ', '—', '-']).trim().to_string();
            entries.push(Entry { date: date.to_string(), title, file: name.clone(), anchor });
        }
    }
    (entries, problems)
}

/// The date of a day number.
pub fn civil(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The list of weeks for docs/log/README.md.
pub fn weeks_list(entries: &[Entry]) -> String {
    let mut files: Vec<&str> = entries.iter().map(|e| e.file.as_str()).collect();
    files.dedup();
    let mut o = String::new();
    for f in files {
        let of: Vec<&Entry> = entries.iter().filter(|e| e.file == f).collect();
        let week = f.trim_end_matches(".md");
        let first = of.last().map_or("", |e| e.date.as_str());
        let last = of.first().map_or("", |e| e.date.as_str());
        o.push_str(&format!(
            "- [{week}]({f}): {} {}, {first} to {last}; the newest: {}.\n",
            of.len(),
            if of.len() == 1 { "entry" } else { "entries" },
            of.first().map_or(String::new(), |e| e.title.trim_end_matches('.').to_string())
        ));
    }
    o
}

/// The records of docs/experiments, by their titles, oldest first.
pub fn experiments_list(root: &Path) -> String {
    let dir = root.join("docs/experiments");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.retain(|n| n.ends_with(".md") && n != "README.md");
    // By date, then by the run's number as a number (run 10 after run 9).
    names.sort_by_key(|n| {
        let date = n.get(..10).unwrap_or("").to_string();
        let num: u32 = n.trim_end_matches(".md").rsplit('-').next().and_then(|x| x.parse().ok()).unwrap_or(0);
        (date, num)
    });
    let mut o = String::new();
    for n in names {
        let text = std::fs::read_to_string(dir.join(&n)).unwrap_or_default();
        let title = crate::md::parse(&text).title().unwrap_or_else(|| n.clone());
        o.push_str(&format!("- [{}]({n})\n", title.replace('[', "\\[").replace(']', "\\]")));
    }
    o
}

/// `text` with the lines between `<!-- NAME: generated ... -->` and
/// `<!-- NAME: end -->` replaced by `body`.
pub fn replace_block(text: &str, name: &str, body: &str, file: &str) -> Result<String, String> {
    let begin = format!("<!-- {name}: generated");
    let end = format!("<!-- {name}: end -->");
    let (Some(a), Some(b)) = (text.find(&begin), text.find(&end)) else {
        return Err(format!("{file}: the lines `{begin} ... -->` and `{end}` are missing"));
    };
    let a_end = a + text[a..].find('\n').ok_or(format!("{file}: the marker line has no end"))? + 1;
    if b < a_end {
        return Err(format!("{file}: the `{name}` markers are in the wrong order"));
    }
    Ok(format!("{}{body}{}", &text[..a_end], &text[b..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(weekday("2026-11-30"), Some(0));
        assert_eq!(weekday("2026-11-24"), Some(1));
        assert_eq!(weekday("2026-11-29"), Some(6));
        assert_eq!(civil(days("2024-02-29").unwrap()), "2024-02-29");
        assert_eq!(civil(days("2026-12-06").unwrap() - 6), "2026-11-30");
        assert_eq!(days("2026-13-01"), None);
    }

    #[test]
    fn blocks_between_markers() {
        let t = "a\n<!-- x: generated by y -->\nold\n<!-- x: end -->\nb\n";
        assert_eq!(
            replace_block(t, "x", "new\n", "f").unwrap(),
            "a\n<!-- x: generated by y -->\nnew\n<!-- x: end -->\nb\n"
        );
        assert!(replace_block("a\n", "x", "", "f").is_err());
    }
}
