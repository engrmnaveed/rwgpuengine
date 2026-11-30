//! A Markdown reader and HTML writer for the subset the repository's documents
//! use. It serves three things: the link check (every relative link and
//! `#anchor` of tracked Markdown), the project view (`cargo xtask site`) and
//! the handover's PDFs (`cargo xtask handoff-pdf`).
//!
//! Supported, as GitHub renders it:
//!
//! - blocks: ATX headings (`#` to `######`), paragraphs, lists (bullets and
//!   numbers, nested by indentation, tight or loose), tables (pipes, a
//!   delimiter row, alignment), fenced code (backticks or tildes), block
//!   quotes, rules, HTML comments (dropped);
//! - inline: code spans, `*em*`, `_em_`, `**strong**`, links, images,
//!   `<https://...>` and bare `https://` links, backslash escapes, `<br>`.
//!
//! Not supported: setext headings, indented code, raw HTML other than `<br>`
//! and comments, reference links, footnotes, strikethrough, task lists, hard
//! breaks by trailing spaces or a backslash, a quote's line without `>`, a
//! table row with more cells than its header (GitHub drops the extra cells,
//! which happens when a code span holds an unescaped `|`). Each of these is a
//! [`Problem`] with its line, never a guess: `cargo xtask docs --check` fails on
//! any of them in a page the project view or a PDF renders.

/// Text inside a block.
#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text(String),
    Code(String),
    Em(Vec<Inline>),
    Strong(Vec<Inline>),
    Link { href: String, children: Vec<Inline> },
    Image { src: String, alt: String },
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        id: String,
        text: Vec<Inline>,
    },
    Para(Vec<Inline>),
    /// `start` is `None` for bullets. A tight list's paragraphs are written
    /// without `<p>`.
    List {
        start: Option<u32>,
        tight: bool,
        items: Vec<Vec<Block>>,
    },
    Table {
        align: Vec<Align>,
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Code {
        lang: String,
        text: String,
    },
    Quote(Vec<Block>),
    Rule,
}

/// Something the reader does not support, at a line of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub what: String,
}

/// A link or an image, as written, and the line it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub line: usize,
    pub href: String,
    pub image: bool,
}

#[derive(Debug, Default)]
pub struct Doc {
    pub blocks: Vec<Block>,
    pub problems: Vec<Problem>,
    pub links: Vec<Target>,
    /// The ids of the headings, as GitHub makes them, in order.
    pub anchors: Vec<String>,
}

impl Doc {
    /// The first heading's text, for a page's title.
    pub fn title(&self) -> Option<String> {
        self.blocks.iter().find_map(|b| match b {
            Block::Heading { text, .. } => Some(plain(text)),
            _ => None,
        })
    }
}

/// Read a Markdown file.
pub fn parse(text: &str) -> Doc {
    let mut r = Reader::default();
    let lines: Vec<(usize, String)> = text.lines().enumerate().map(|(i, l)| (i + 1, l.to_string())).collect();
    for (n, l) in &lines {
        if l.contains('\t') {
            r.problem(*n, "a tab: indent with spaces");
        }
    }
    let blocks = r.blocks(&lines);
    let mut doc = Doc { blocks, problems: r.problems, links: r.links, anchors: Vec::new() };
    let mut seen: Vec<String> = Vec::new();
    assign_ids(&mut doc.blocks, &mut seen);
    doc.anchors = seen;
    doc
}

/// GitHub's id for a heading's text: lower case; letters, digits, `_`, `-`
/// and spaces kept, spaces made `-`, everything else dropped.
pub fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

fn assign_ids(blocks: &mut [Block], seen: &mut Vec<String>) {
    for b in blocks {
        match b {
            Block::Heading { id, text, .. } => {
                let base = slug(&plain(text));
                let mut candidate = base.clone();
                let mut n = 0;
                while seen.contains(&candidate) {
                    n += 1;
                    candidate = format!("{base}-{n}");
                }
                seen.push(candidate.clone());
                *id = candidate;
            }
            Block::Quote(inner) => assign_ids(inner, seen),
            Block::List { items, .. } => {
                for item in items {
                    assign_ids(item, seen);
                }
            }
            _ => {}
        }
    }
}

/// The text of inlines with their formatting dropped.
pub fn plain(inlines: &[Inline]) -> String {
    let mut s = String::new();
    for i in inlines {
        match i {
            Inline::Text(t) | Inline::Code(t) => s.push_str(t),
            Inline::Em(c) | Inline::Strong(c) | Inline::Link { children: c, .. } => s.push_str(&plain(c)),
            Inline::Image { alt, .. } => s.push_str(alt),
            Inline::Break => s.push(' '),
        }
    }
    s
}

#[derive(Default)]
struct Reader {
    problems: Vec<Problem>,
    links: Vec<Target>,
}

fn indent_of(s: &str) -> usize {
    s.len() - s.trim_start_matches(' ').len()
}

fn is_blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn is_rule(t: &str) -> bool {
    let t = t.trim_end();
    let Some(c) = t.chars().next() else { return false };
    matches!(c, '-' | '*' | '_')
        && t.chars().filter(|x| *x != ' ').count() >= 3
        && t.chars().all(|x| x == c || x == ' ')
}

fn fence_of(t: &str) -> Option<(char, usize)> {
    let c = t.chars().next()?;
    if c != '`' && c != '~' {
        return None;
    }
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

fn heading_of(t: &str) -> Option<(u8, &str)> {
    let n = t.chars().take_while(|c| *c == '#').count();
    if n == 0 || n > 6 {
        return None;
    }
    let rest = &t[n..];
    if rest.is_empty() {
        return Some((n as u8, ""));
    }
    rest.starts_with(' ').then(|| (n as u8, rest.trim().trim_end_matches('#').trim_end()))
}

/// A list marker at the start of `t`: (number or None for a bullet, marker
/// width including the spaces after it).
fn marker_of(t: &str) -> Option<(Option<u32>, usize)> {
    let b = t.as_bytes();
    let (num, w) = if matches!(b.first(), Some(b'-' | b'*' | b'+')) {
        (None, 1)
    } else {
        let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 9 || !matches!(b.get(digits), Some(b'.' | b')')) {
            return None;
        }
        (t[..digits].parse::<u32>().ok(), digits + 1)
    };
    match b.get(w) {
        None => Some((num, w + 1)),
        Some(b' ') => {
            let spaces = b[w..].iter().take_while(|c| **c == b' ').count();
            // Five or more spaces: the content is indented code after one space.
            Some((num, w + if spaces > 4 { 1 } else { spaces }))
        }
        _ => None,
    }
}

fn is_delimiter_row(t: &str) -> bool {
    let t = t.trim();
    if !t.contains('-') || !(t.starts_with('|') || t.contains('|')) {
        return false;
    }
    split_row(t).iter().all(|c| {
        let c = c.trim();
        !c.is_empty() && c.trim_start_matches(':').trim_end_matches(':').chars().all(|x| x == '-') && c.contains('-')
    })
}

/// The cells of a table row: split at every `|` that is not escaped (GitHub
/// splits inside code spans too).
fn split_row(t: &str) -> Vec<String> {
    let t = t.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = if t.ends_with('|') && !t.ends_with("\\|") { &t[..t.len() - 1] } else { t };
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cur.push_str("\\|");
            chars.next();
        } else if c == '|' {
            cells.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    cells.push(cur);
    cells.into_iter().map(|c| c.trim().to_string()).collect()
}

impl Reader {
    fn problem(&mut self, line: usize, what: &str) {
        self.problems.push(Problem { line, what: what.to_string() });
    }

    /// Does `t` (a trimmed line) start a block other than a paragraph?
    fn starts_block(t: &str, next: Option<&str>) -> bool {
        fence_of(t).is_some()
            || heading_of(t).is_some()
            || t.starts_with('>')
            || t.starts_with("<!--")
            || is_rule(t)
            || marker_of(t).is_some_and(|(n, _)| n.is_none_or(|n| n == 1))
            || (t.starts_with('|') && next.is_some_and(is_delimiter_row))
    }

    fn blocks(&mut self, lines: &[(usize, String)]) -> Vec<Block> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            let (ln, line) = (&lines[i].0, lines[i].1.as_str());
            let ln = *ln;
            if is_blank(line) {
                i += 1;
                continue;
            }
            let ind = indent_of(line);
            let t = &line[ind..];
            if ind >= 4 {
                self.problem(ln, "indented code is not supported: use a fenced block");
            }
            if let Some((fc, fnum)) = fence_of(t) {
                let lang = t[fnum..].trim().to_string();
                let mut text = String::new();
                let mut j = i + 1;
                let mut closed = false;
                while j < lines.len() {
                    let l = lines[j].1.as_str();
                    let lt = l.trim_start_matches(' ');
                    if fence_of(lt).is_some_and(|(c, n)| c == fc && n >= fnum) && lt.trim_end().chars().all(|c| c == fc)
                    {
                        closed = true;
                        break;
                    }
                    let strip = indent_of(l).min(ind);
                    text.push_str(&l[strip..]);
                    text.push('\n');
                    j += 1;
                }
                if !closed {
                    self.problem(ln, "a fenced code block that is never closed");
                }
                out.push(Block::Code { lang, text });
                i = j + 1;
                continue;
            }
            if t.starts_with("<!--") {
                let mut j = i;
                while j < lines.len() && !lines[j].1.contains("-->") {
                    j += 1;
                }
                if j == lines.len() {
                    self.problem(ln, "an HTML comment that is never closed");
                }
                i = j + 1;
                continue;
            }
            if let Some((level, text)) = heading_of(t) {
                let text = self.inlines(text, ln);
                out.push(Block::Heading { level, id: String::new(), text });
                i += 1;
                continue;
            }
            if t.starts_with('>') {
                let mut inner = Vec::new();
                let mut j = i;
                while j < lines.len() {
                    let l = lines[j].1.trim_start();
                    let Some(rest) = l.strip_prefix('>') else { break };
                    inner.push((lines[j].0, rest.strip_prefix(' ').unwrap_or(rest).to_string()));
                    j += 1;
                }
                if let Some((n, l)) = lines.get(j)
                    && !is_blank(l)
                    && !Self::starts_block(l.trim_start(), lines.get(j + 1).map(|x| x.1.as_str()))
                {
                    self.problem(
                        *n,
                        "a quote's line without `>` (GitHub joins it to the quote): add `>` or a blank line",
                    );
                }
                out.push(Block::Quote(self.blocks(&inner)));
                i = j;
                continue;
            }
            if t.starts_with('|') && lines.get(i + 1).is_some_and(|l| is_delimiter_row(&l.1)) {
                i = self.table(lines, i, &mut out);
                continue;
            }
            if is_rule(t) {
                out.push(Block::Rule);
                i += 1;
                continue;
            }
            if marker_of(t).is_some() {
                i = self.list(lines, i, &mut out);
                continue;
            }
            // A paragraph: lines up to a blank line or another block. (Raw HTML
            // in it is a problem of the inline reader.)
            let mut text = String::from(t.trim_end());
            let mut j = i + 1;
            while j < lines.len() {
                let l = lines[j].1.as_str();
                if is_blank(l) {
                    break;
                }
                let lt = l.trim_start();
                if indent_of(l) < 4 && (lt.starts_with("===") || (lt.starts_with("---") && is_rule(lt))) {
                    self.problem(
                        lines[j].0,
                        "a setext heading (a line of `=` or `-` under text) is not supported: use `#`",
                    );
                    j += 1;
                    break;
                }
                if Self::starts_block(lt, lines.get(j + 1).map(|x| x.1.as_str())) {
                    break;
                }
                text.push('\n');
                text.push_str(lt.trim_end());
                j += 1;
            }
            if text.ends_with('\\') {
                self.problem(lines[j - 1].0, "a hard break by a trailing backslash is not supported");
            }
            let inl = self.inlines(&text, ln);
            out.push(Block::Para(inl));
            i = j;
        }
        out
    }

    fn table(&mut self, lines: &[(usize, String)], i: usize, out: &mut Vec<Block>) -> usize {
        let head_cells = split_row(&lines[i].1);
        let align: Vec<Align> = split_row(&lines[i + 1].1)
            .iter()
            .map(|c| match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (true, false) => Align::Left,
                (false, true) => Align::Right,
                _ => Align::None,
            })
            .collect();
        if align.len() != head_cells.len() {
            self.problem(lines[i + 1].0, "a table's delimiter row has another number of cells than its header");
        }
        let width = head_cells.len();
        let head = head_cells.iter().map(|c| self.inlines(c, lines[i].0)).collect();
        let mut rows = Vec::new();
        let mut j = i + 2;
        while j < lines.len() {
            let (n, l) = (&lines[j].0, lines[j].1.trim());
            if l.is_empty() || !l.starts_with('|') {
                break;
            }
            let mut cells = split_row(l);
            if cells.len() > width {
                self.problem(
                    *n,
                    &format!(
                        "a table row with {} cells under a header of {width}: GitHub drops the rest (escape a `|` in code as `\\|`)",
                        cells.len()
                    ),
                );
            }
            cells.resize(width, String::new());
            rows.push(cells.iter().map(|c| self.inlines(c, *n)).collect());
            j += 1;
        }
        out.push(Block::Table { align, head, rows });
        j
    }

    fn list(&mut self, lines: &[(usize, String)], i: usize, out: &mut Vec<Block>) -> usize {
        let first = lines[i].1.as_str();
        let base = indent_of(first);
        let (start, _) = marker_of(&first[base..]).expect("a list marker");
        let ordered = start.is_some();
        let mut items: Vec<Vec<(usize, String)>> = Vec::new();
        let mut loose = false;
        let mut content = 0;
        let mut j = i;
        let mut last_blank = false;
        while j < lines.len() {
            let (n, l) = (lines[j].0, lines[j].1.as_str());
            if is_blank(l) {
                // The list goes on if what follows is indented into the item or
                // is another item of this list.
                let next = lines[j + 1..].iter().find(|x| !is_blank(&x.1));
                let goes_on = next.is_some_and(|x| {
                    let ni = indent_of(&x.1);
                    ni >= content
                        || (ni >= base
                            && ni < content
                            && marker_of(&x.1[ni..]).is_some_and(|(s, _)| s.is_some() == ordered))
                });
                if !goes_on {
                    break;
                }
                if let Some(item) = items.last_mut() {
                    item.push((n, String::new()));
                }
                last_blank = true;
                j += 1;
                continue;
            }
            let ind = indent_of(l);
            let t = &l[ind..];
            if ind >= base
                && ind < base + 4
                && (items.is_empty() || ind < content)
                && let Some((s, w)) = marker_of(t)
            {
                if s.is_some() != ordered || ind < base {
                    break;
                }
                if last_blank && !items.is_empty() {
                    loose = true;
                }
                content = ind + w;
                let rest = if t.len() >= w { &t[w..] } else { "" };
                items.push(vec![(n, rest.to_string())]);
                last_blank = false;
                j += 1;
                continue;
            }
            if ind >= content {
                if let Some(item) = items.last_mut() {
                    item.push((n, l[content..].to_string()));
                }
                last_blank = false;
                j += 1;
                continue;
            }
            // A lazy line: it continues the item's paragraph, unless it starts a block.
            if !last_blank && ind < content && !Self::starts_block(t, lines.get(j + 1).map(|x| x.1.as_str())) {
                if let Some(item) = items.last_mut() {
                    item.push((n, t.to_string()));
                }
                j += 1;
                continue;
            }
            break;
        }
        let mut blocks_of_items = Vec::new();
        for item in &items {
            // A blank line between two blocks of one item makes the list loose.
            let mut seen_text = false;
            let mut gap = false;
            for (_, l) in item {
                if is_blank(l) {
                    gap = seen_text;
                } else {
                    if gap {
                        loose = true;
                    }
                    seen_text = true;
                }
            }
            blocks_of_items.push(self.blocks(item));
        }
        out.push(Block::List { start, tight: !loose, items: blocks_of_items });
        j
    }

    /// Inline text. `line` is the line `s` starts on; `s` may hold newlines.
    fn inlines(&mut self, s: &str, line: usize) -> Vec<Inline> {
        let chars: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        self.inline_run(&chars, 0, chars.len(), line, &mut out);
        merge_text(out)
    }

    fn line_at(chars: &[char], pos: usize, line: usize) -> usize {
        line + chars[..pos.min(chars.len())].iter().filter(|c| **c == '\n').count()
    }

    fn inline_run(&mut self, c: &[char], from: usize, to: usize, line: usize, out: &mut Vec<Inline>) {
        let mut text = String::new();
        let mut i = from;
        let flush = |text: &mut String, out: &mut Vec<Inline>| {
            if !text.is_empty() {
                out.push(Inline::Text(std::mem::take(text)));
            }
        };
        while i < to {
            let ch = c[i];
            match ch {
                '\\' if i + 1 < to && c[i + 1].is_ascii_punctuation() => {
                    text.push(c[i + 1]);
                    i += 2;
                }
                '\n' => {
                    text.push(' ');
                    i += 1;
                }
                '`' => {
                    let n = run(c, i, to, '`');
                    match find_run(c, i + n, to, '`', n) {
                        Some(end) => {
                            flush(&mut text, out);
                            let mut code: String =
                                c[i + n..end].iter().map(|x| if *x == '\n' { ' ' } else { *x }).collect();
                            code = code.replace("\\|", "|");
                            if code.len() >= 2 && code.starts_with(' ') && code.ends_with(' ') && code.trim() != "" {
                                code = code[1..code.len() - 1].to_string();
                            }
                            out.push(Inline::Code(code));
                            i = end + n;
                        }
                        None => {
                            text.extend(std::iter::repeat_n('`', n));
                            i += n;
                        }
                    }
                }
                '!' if i + 1 < to && c[i + 1] == '[' => match self.link_at(c, i + 1, to, line) {
                    Some((children, href, end)) => {
                        flush(&mut text, out);
                        self.links.push(Target { line: Self::line_at(c, i, line), href: href.clone(), image: true });
                        out.push(Inline::Image { src: href, alt: plain(&children) });
                        i = end;
                    }
                    None => {
                        text.push('!');
                        i += 1;
                    }
                },
                '[' => match self.link_at(c, i, to, line) {
                    Some((children, href, end)) => {
                        flush(&mut text, out);
                        self.links.push(Target { line: Self::line_at(c, i, line), href: href.clone(), image: false });
                        out.push(Inline::Link { href, children });
                        i = end;
                    }
                    None => {
                        if let Some(close) = matching(c, i, to, '[', ']')
                            && close + 1 < to
                            && c[close + 1] == '['
                        {
                            self.problem(
                                Self::line_at(c, i, line),
                                "a reference link is not supported: write the address",
                            );
                        }
                        if i + 1 < to && c[i + 1] == '^' {
                            self.problem(Self::line_at(c, i, line), "a footnote is not supported");
                        }
                        text.push('[');
                        i += 1;
                    }
                },
                '<' => {
                    let rest: String = c[i..to.min(i + 200)].iter().collect();
                    if let Some(end) = rest.find('>')
                        && (rest.starts_with("<https://") || rest.starts_with("<http://"))
                        && !rest[..end].contains(char::is_whitespace)
                    {
                        flush(&mut text, out);
                        let url = rest[1..end].to_string();
                        self.links.push(Target { line: Self::line_at(c, i, line), href: url.clone(), image: false });
                        out.push(Inline::Link { href: url.clone(), children: vec![Inline::Text(url)] });
                        i += rest[..=end].chars().count();
                    } else if rest.starts_with("<br>") || rest.starts_with("<br/>") || rest.starts_with("<br />") {
                        flush(&mut text, out);
                        out.push(Inline::Break);
                        i += rest.find('>').map_or(4, |e| e + 1);
                    } else if rest.len() > 1
                        && rest[1..].starts_with(|x: char| x.is_ascii_alphabetic() || x == '/' || x == '!')
                    {
                        let tag: String = rest.chars().take_while(|x| *x != '>').take(30).collect();
                        self.problem(
                            Self::line_at(c, i, line),
                            &format!("raw HTML `{tag}>` is not supported: put it in a code span"),
                        );
                        text.push('<');
                        i += 1;
                    } else {
                        text.push('<');
                        i += 1;
                    }
                }
                'h' if (i == from || !c[i - 1].is_alphanumeric())
                    && (starts_with(c, i, to, "https://") || starts_with(c, i, to, "http://")) =>
                {
                    let mut end = i;
                    while end < to && !c[end].is_whitespace() && c[end] != '<' {
                        end += 1;
                    }
                    while end > i && matches!(c[end - 1], '.' | ',' | ':' | ';' | '!' | '?' | '\'' | '"' | '*' | '_') {
                        end -= 1;
                    }
                    // A closing parenthesis belongs to the address only if it opened one.
                    while end > i
                        && c[end - 1] == ')'
                        && c[i..end].iter().filter(|x| **x == ')').count()
                            > c[i..end].iter().filter(|x| **x == '(').count()
                    {
                        end -= 1;
                    }
                    flush(&mut text, out);
                    let url: String = c[i..end].iter().collect();
                    self.links.push(Target { line: Self::line_at(c, i, line), href: url.clone(), image: false });
                    out.push(Inline::Link { href: url.clone(), children: vec![Inline::Text(url)] });
                    i = end;
                }
                '*' | '_' => {
                    let n = run(c, i, to, ch).min(3);
                    let prev = if i == from { ' ' } else { c[i - 1] };
                    let next = c.get(i + n).copied().filter(|_| i + n < to).unwrap_or(' ');
                    let can_open = !next.is_whitespace()
                        && (!next.is_ascii_punctuation() || prev.is_whitespace() || prev.is_ascii_punctuation())
                        && (ch == '*' || !prev.is_alphanumeric());
                    let close = if can_open { find_closer(c, i + n, to, ch, n) } else { None };
                    match close {
                        Some(end) => {
                            flush(&mut text, out);
                            let mut inner = Vec::new();
                            self.inline_run(c, i + n, end, line, &mut inner);
                            let inner = merge_text(inner);
                            out.push(match n {
                                1 => Inline::Em(inner),
                                2 => Inline::Strong(inner),
                                _ => Inline::Strong(vec![Inline::Em(inner)]),
                            });
                            i = end + n;
                        }
                        None => {
                            text.extend(std::iter::repeat_n(ch, run(c, i, to, ch)));
                            i += run(c, i, to, ch);
                        }
                    }
                }
                '~' if i + 1 < to && c[i + 1] == '~' => {
                    self.problem(Self::line_at(c, i, line), "strikethrough (`~~`) is not supported");
                    text.push_str("~~");
                    i += 2;
                }
                _ => {
                    text.push(ch);
                    i += 1;
                }
            }
        }
        flush(&mut text, out);
    }

    /// A link at `c[i] == '['`: its children, its address and the index after it.
    fn link_at(&mut self, c: &[char], i: usize, to: usize, line: usize) -> Option<(Vec<Inline>, String, usize)> {
        let close = matching(c, i, to, '[', ']')?;
        if close + 1 >= to || c[close + 1] != '(' {
            return None;
        }
        let end = matching(c, close + 1, to, '(', ')')?;
        let inside: String = c[close + 2..end].iter().collect();
        let inside = inside.trim();
        // An optional title after the address: [text](address "title").
        let href = match inside.find(" \"") {
            Some(p) if inside.ends_with('"') => &inside[..p],
            _ => inside,
        };
        let href = href.trim_start_matches('<').trim_end_matches('>').to_string();
        let mut children = Vec::new();
        self.inline_run(c, i + 1, close, line, &mut children);
        Some((merge_text(children), href, end + 1))
    }
}

fn starts_with(c: &[char], i: usize, to: usize, s: &str) -> bool {
    let n = s.chars().count();
    i + n <= to && c[i..i + n].iter().copied().eq(s.chars())
}

fn run(c: &[char], i: usize, to: usize, ch: char) -> usize {
    c[i..to].iter().take_while(|x| **x == ch).count()
}

/// The start of the next run of exactly `n` backticks.
fn find_run(c: &[char], from: usize, to: usize, ch: char, n: usize) -> Option<usize> {
    let mut i = from;
    while i < to {
        if c[i] == ch {
            let m = run(c, i, to, ch);
            if m == n {
                return Some(i);
            }
            i += m;
        } else {
            i += 1;
        }
    }
    None
}

/// The index of the bracket that closes the one at `i`, skipping code spans
/// and escapes.
fn matching(c: &[char], i: usize, to: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    let mut j = i;
    while j < to {
        match c[j] {
            '\\' => j += 1,
            '`' => {
                let n = run(c, j, to, '`');
                if let Some(e) = find_run(c, j + n, to, '`', n) {
                    j = e + n - 1;
                } else {
                    j += n - 1;
                }
            }
            x if x == open => depth += 1,
            x if x == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// Where a run of `n` emphasis characters closes the one that opened before
/// `from`: right-flanking, and for `_` not inside a word. Code spans and links
/// are skipped.
fn find_closer(c: &[char], from: usize, to: usize, ch: char, n: usize) -> Option<usize> {
    let mut j = from;
    while j < to {
        match c[j] {
            '\\' => j += 2,
            '`' => {
                let m = run(c, j, to, '`');
                j = find_run(c, j + m, to, '`', m).map_or(j + m, |e| e + m);
            }
            '[' => j = matching(c, j, to, '[', ']').map_or(j + 1, |e| e + 1),
            x if x == ch => {
                let m = run(c, j, to, ch);
                let prev = c[j - 1];
                let next = if j + m < to { c[j + m] } else { ' ' };
                let right = !prev.is_whitespace()
                    && (!prev.is_ascii_punctuation() || next.is_whitespace() || next.is_ascii_punctuation());
                if m >= n && right && (ch == '*' || !next.is_alphanumeric()) && j > from {
                    // `**a** b*` style runs longer than the opener close at their end.
                    return Some(j + m - n);
                }
                j += m;
            }
            _ => j += 1,
        }
    }
    None
}

fn merge_text(v: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for i in v {
        if let (Some(Inline::Text(a)), Inline::Text(b)) = (out.last_mut(), &i) {
            a.push_str(b);
            continue;
        }
        out.push(i);
    }
    out
}

// ---------------------------------------------------------------------------
// HTML

/// Escape text for HTML.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(ch),
        }
    }
    o
}

/// How a page's links and images are written: the address as the Markdown
/// gives it in, the address the HTML gets out.
pub trait Links {
    fn link(&self, href: &str) -> String;
    fn image(&self, src: &str) -> String;
}

/// Addresses as written (for the tests).
#[cfg(test)]
pub struct AsWritten;

#[cfg(test)]
impl Links for AsWritten {
    fn link(&self, href: &str) -> String {
        href.to_string()
    }
    fn image(&self, src: &str) -> String {
        src.to_string()
    }
}

pub fn html(blocks: &[Block], links: &dyn Links) -> String {
    let mut o = String::new();
    write_blocks(&mut o, blocks, links, false);
    o
}

fn write_blocks(o: &mut String, blocks: &[Block], links: &dyn Links, tight: bool) {
    for b in blocks {
        match b {
            Block::Heading { level, id, text } => {
                o.push_str(&format!(
                    "<h{level} id=\"{id}\">{}<a class=\"anchor\" href=\"#{id}\" aria-label=\"Link to this section\">#</a></h{level}>\n",
                    inline_html(text, links),
                    id = esc(id)
                ));
            }
            Block::Para(i) if tight => {
                o.push_str(&inline_html(i, links));
                o.push('\n');
            }
            Block::Para(i) => {
                o.push_str("<p>");
                o.push_str(&inline_html(i, links));
                o.push_str("</p>\n");
            }
            Block::List { start, tight, items } => {
                match start {
                    None => o.push_str("<ul>\n"),
                    Some(1) => o.push_str("<ol>\n"),
                    Some(n) => o.push_str(&format!("<ol start=\"{n}\">\n")),
                }
                for item in items {
                    o.push_str("<li>");
                    write_blocks(o, item, links, *tight);
                    o.push_str("</li>\n");
                }
                o.push_str(if start.is_none() { "</ul>\n" } else { "</ol>\n" });
            }
            Block::Table { align, head, rows } => {
                o.push_str("<div class=\"table\"><table>\n<thead><tr>");
                for (k, cell) in head.iter().enumerate() {
                    o.push_str(&format!("<th{}>{}</th>", align_attr(align.get(k)), inline_html(cell, links)));
                }
                o.push_str("</tr></thead>\n<tbody>\n");
                for row in rows {
                    o.push_str("<tr>");
                    for (k, cell) in row.iter().enumerate() {
                        o.push_str(&format!("<td{}>{}</td>", align_attr(align.get(k)), inline_html(cell, links)));
                    }
                    o.push_str("</tr>\n");
                }
                o.push_str("</tbody>\n</table></div>\n");
            }
            Block::Code { lang, text } => {
                let class = if lang.is_empty() { String::new() } else { format!(" class=\"language-{}\"", esc(lang)) };
                o.push_str(&format!("<pre><code{class}>{}</code></pre>\n", esc(text)));
            }
            Block::Quote(inner) => {
                o.push_str("<blockquote>\n");
                write_blocks(o, inner, links, false);
                o.push_str("</blockquote>\n");
            }
            Block::Rule => o.push_str("<hr>\n"),
        }
    }
}

fn align_attr(a: Option<&Align>) -> &'static str {
    match a {
        Some(Align::Left) => " style=\"text-align:left\"",
        Some(Align::Center) => " style=\"text-align:center\"",
        Some(Align::Right) => " style=\"text-align:right\"",
        _ => "",
    }
}

pub fn inline_html(inlines: &[Inline], links: &dyn Links) -> String {
    let mut o = String::new();
    for i in inlines {
        match i {
            Inline::Text(t) => o.push_str(&esc(t)),
            Inline::Code(t) => o.push_str(&format!("<code>{}</code>", esc(t))),
            Inline::Em(c) => o.push_str(&format!("<em>{}</em>", inline_html(c, links))),
            Inline::Strong(c) => o.push_str(&format!("<strong>{}</strong>", inline_html(c, links))),
            Inline::Link { href, children } => {
                let to = links.link(href);
                let external = to.starts_with("https://") || to.starts_with("http://");
                let rel = if external { " rel=\"noopener\"" } else { "" };
                o.push_str(&format!("<a href=\"{}\"{rel}>{}</a>", esc(&to), inline_html(children, links)));
            }
            Inline::Image { src, alt } => {
                o.push_str(&format!("<img src=\"{}\" alt=\"{}\" loading=\"lazy\">", esc(&links.image(src)), esc(alt)))
            }
            Inline::Break => o.push_str("<br>"),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(md: &str) -> String {
        let d = parse(md);
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        html(&d.blocks, &AsWritten)
    }

    #[test]
    fn slugs_are_githubs() {
        assert_eq!(slug("Direction update — 2026-11-25 (owner)"), "direction-update--2026-11-25-owner");
        assert_eq!(
            slug("Note 2026-11-26: faces in one plane, and cards on a floor"),
            "note-2026-11-26-faces-in-one-plane-and-cards-on-a-floor"
        );
        assert_eq!(slug("`rwgpu export web`"), "rwgpu-export-web");
        assert_eq!(slug("As built (step 6, piece 4, 2026-11-30)"), "as-built-step-6-piece-4-2026-11-30");
        let d = parse("# A\n\n## A\n\n### `x_y` and *z*\n");
        assert_eq!(d.anchors, ["a", "a-1", "x_y-and-z"]);
    }

    #[test]
    fn blocks() {
        assert_eq!(
            h("# Title\n\nSome *text* and **more**.\n"),
            "<h1 id=\"title\">Title<a class=\"anchor\" href=\"#title\" aria-label=\"Link to this section\">#</a></h1>\n<p>Some <em>text</em> and <strong>more</strong>.</p>\n"
        );
        assert_eq!(h("- a\n- b\n  more\n"), "<ul>\n<li>a\n</li>\n<li>b more\n</li>\n</ul>\n");
        assert_eq!(h("1. a\n\n2. b\n"), "<ol>\n<li><p>a</p>\n</li>\n<li><p>b</p>\n</li>\n</ol>\n");
        assert_eq!(h("3. c\n"), "<ol start=\"3\">\n<li>c\n</li>\n</ol>\n");
        assert_eq!(h("- a\n  - b\n- c\n"), "<ul>\n<li>a\n<ul>\n<li>b\n</li>\n</ul>\n</li>\n<li>c\n</li>\n</ul>\n");
        assert_eq!(h("> quoted\n> more\n"), "<blockquote>\n<p>quoted more</p>\n</blockquote>\n");
        assert_eq!(
            h("```rust\nlet a = 1 < 2;\n```\n"),
            "<pre><code class=\"language-rust\">let a = 1 &lt; 2;\n</code></pre>\n"
        );
        assert_eq!(h("text\n\n---\n\nmore\n"), "<p>text</p>\n<hr>\n<p>more</p>\n");
        assert_eq!(h("<!-- a\ncomment -->\ntext\n"), "<p>text</p>\n");
        let t = h("| a | b |\n|:--|--:|\n| `x \\| y` | [l](u.md) |\n");
        assert!(t.contains("<th style=\"text-align:left\">a</th><th style=\"text-align:right\">b</th>"), "{t}");
        assert!(t.contains("<td style=\"text-align:left\"><code>x | y</code></td>"), "{t}");
    }

    #[test]
    fn a_list_item_holds_code_and_a_paragraph_after_it() {
        let out = h("1. Run:\n\n   ```bash\n   cargo test\n   ```\n\n2. Then this.\n");
        assert!(
            out.contains("<li><p>Run:</p>\n<pre><code class=\"language-bash\">cargo test\n</code></pre>\n</li>"),
            "{out}"
        );
    }

    #[test]
    fn inline() {
        assert_eq!(h("a `b*c*` d"), "<p>a <code>b*c*</code> d</p>\n");
        assert_eq!(h("rwgpuengine_core and snake_case_name"), "<p>rwgpuengine_core and snake_case_name</p>\n");
        assert_eq!(h("_em_ and 2 * 3 * 4"), "<p><em>em</em> and 2 * 3 * 4</p>\n");
        assert_eq!(
            h("see <https://a.b/c> and https://x.y/z."),
            "<p>see <a href=\"https://a.b/c\" rel=\"noopener\">https://a.b/c</a> and <a href=\"https://x.y/z\" rel=\"noopener\">https://x.y/z</a>.</p>\n"
        );
        assert_eq!(
            h("![alt](p.svg) [**b** c](d.md#e)"),
            "<p><img src=\"p.svg\" alt=\"alt\" loading=\"lazy\"> <a href=\"d.md#e\"><strong>b</strong> c</a></p>\n"
        );
        assert_eq!(h("a<br>b \\*c\\*"), "<p>a<br>b *c*</p>\n");
        assert_eq!(h("**`rwgpu`** (b)"), "<p><strong><code>rwgpu</code></strong> (b)</p>\n");
        assert_eq!(h("(**a** and *b*)."), "<p>(<strong>a</strong> and <em>b</em>).</p>\n");
    }

    #[test]
    fn links_are_listed_with_their_lines() {
        let d = parse("# T\n\nline [a](a.md)\nand [b](b.md#x)\n\n| c |\n|---|\n| [c](c/) |\n");
        let got: Vec<(usize, &str)> = d.links.iter().map(|l| (l.line, l.href.as_str())).collect();
        assert_eq!(got, [(3, "a.md"), (4, "b.md#x"), (8, "c/")]);
    }

    #[test]
    fn what_is_not_supported_is_a_problem() {
        let lines = |md: &str| parse(md).problems.iter().map(|p| p.line).collect::<Vec<_>>();
        assert_eq!(lines("Title\n=====\n"), [2]);
        assert_eq!(lines("text\n\n    code\n"), [3]);
        assert_eq!(lines("<div>x</div>\n"), [1, 1]);
        assert_eq!(lines("a <span>b</span>\n"), [1, 1]);
        assert_eq!(lines("[a][b]\n"), [1]);
        assert_eq!(lines("a ~~b~~\n"), [1, 1]);
        assert_eq!(lines("> a\nb\n"), [2]);
        assert_eq!(lines("| a |\n|---|\n| `x | y` |\n"), [3]);
        assert_eq!(lines("```\nnever closed\n"), [1]);
        assert!(lines("`<name>` and `~~gg`\n").is_empty());
    }
}
