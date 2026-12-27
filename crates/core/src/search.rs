//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.

/// is it a Chinese character, which many Japanese names have as well?
pub fn chinese(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}
pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' | 'ľ' | 'ĺ' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ő' => 'o',
        'ř' | 'ŕ' => 'r',
        'ś' | 'š' | 'ß' | 'ș' | 'ş' => 's',
        'ť' | 'ț' | 'ţ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' => 'y',
        // Letters of full width, and katakana as hiragana
        c @ '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        c @ '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        c => c,
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere.
pub fn score(query: &str, name: &str) -> Option<i32> {
    every_word(query, name, word_score).map(|s| s - name.chars().count() as i32 / 4)
}
/// how many letters of `query` are wrong or missing if it stands for `name`. A word may have one typing error, a long
/// one two
pub fn typos(query: &str, name: &str) -> Option<i32> {
    every_word(query, name, |q, low, start| {
        let there = low.windows(q.len()).any(|w| w == q);
        there.then_some(0).or_else(|| mistyped(q, low, start).into_iter().chain(skipped(q, low, start)).min())
    })
}
fn every_word(query: &str, name: &str, how: impl Fn(&[char], &[char], &dyn Fn(usize) -> bool) -> Option<i32>) -> Option<i32> {
    let name: Vec<char> = name.chars().collect();
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        any = true;
        let q: Vec<char> = word.chars().map(fold).collect();
        total += how(&q, &low, &start)?;
    }
    any.then_some(total)
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            let s = if i == 0 && n == low.len() {
                1000
            } else if i == 0 {
                800
            } else if start(i) {
                600
            } else {
                300 - i.min(40) as i32
            };
            best = best.max(Some(s + n as i32 * 4));
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials: Vec<char> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]).collect();
    if n >= 2 && initials.starts_with(q) {
        return Some(500 + n as i32 * 4);
    }
    skipped(q, low, start).map(|gaps| 200 - gaps * 15)
}
/// Letters in order, starting at a word, without big holes: how many are left out
fn skipped(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(gaps)
        })
        .min()
}
/// how many typing errors there are in `q` if a word of the name is meant, or the beginning of one
fn mistyped(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    let most = match n {
        0..=3 => return None,
        4..=7 => 1,
        _ => 2,
    };
    let at = |i: usize| {
        let word = &low[i..low.len().min(i + n + most as usize)];
        // The first letter is right, or has changed places with the second
        if word[0] != q[0] && !word.starts_with(&[q[1], q[0]]) {
            return None;
        }
        // The beginning of a word needs more letters than a whole one, and another letter among four makes another word
        let ends = |j: usize| n > 5 && word[j - 1] == q[n - 1] || low.get(i + j).is_none_or(|c| !c.is_alphanumeric());
        let fits = |j: usize| ends(j) && (n > 4 || j == n && q.iter().all(|c| word.contains(c)));
        errors(q, word).into_iter().enumerate().skip(1).filter(|&(j, e)| e <= most && fits(j)).map(|x| x.1).min()
    };
    (0..low.len()).filter(|&i| start(i)).filter_map(at).min()
}
/// the letters that are wrong, missing, needless or have changed places between `q` and every beginning of `word`
fn errors(q: &[char], word: &[char]) -> Vec<i32> {
    let (mut before, mut last) = (vec![], (0..=word.len() as i32).collect::<Vec<_>>());
    for (i, &a) in q.iter().enumerate() {
        let mut row = vec![i as i32 + 1];
        for (j, &b) in word.iter().enumerate() {
            let mut e = (last[j] + (a != b) as i32).min(last[j + 1] + 1).min(row[j] + 1);
            if i > 0 && j > 0 && a == word[j - 1] && b == q[i - 1] {
                e = e.min(before[j - 1] + 1);
            }
            row.push(e);
        }
        before = std::mem::replace(&mut last, row);
    }
    last
}
/// what names look like that a word may stand for with one typing error, for Windows to search (`?` is any letter, `*`
/// any number of them)
pub fn patterns(word: &str) -> Vec<String> {
    let w: Vec<char> = word.chars().collect();
    let text = |c: &[char]| c.iter().collect::<String>();
    let mut v = vec![];
    if w.len() > 3 {
        for i in 1..w.len() {
            let (a, b) = (text(&w[..i]), text(&w[i + 1..]));
            v.push(format!("*{}{}{}{b}*", text(&w[..i - 1]), w[i], w[i - 1]));
            if w.len() > 6 {
                // So much is left that anything may be in its place
                v.push(format!("*{a}*{b}*"));
                continue;
            }
            if w.len() > 4 {
                v.push(format!("*{a}?{}{b}*", w[i]));
                // Without the last letter there is nothing that could be in its place
                v.extend((i + 1 < w.len()).then(|| format!("*{a}?{b}*")));
                v.push(format!("*{a}{b}*"));
            }
        }
    }
    v
}

/// Apps of Windows whose package has a name from long ago
const RENAMED: [(&str, &str); 9] = [
    ("Getstarted", "Tips"),
    ("ScreenSketch", "Snipping Tool"),
    ("SecHealthUI", "Windows Security"),
    ("WebExperienceHost", "Get Started"),
    ("WindowsAlarms", "Clock"),
    ("YourPhone", "Phone Link"),
    ("ZuneMusic", "Media Player"),
    ("ZuneVideo", "Movies & TV"),
    ("immersivecontrolpanel", "Settings"),
];
/// the names an app from the Store has in its id, which are English in every language of Windows
pub fn inner_names(id: &str) -> Vec<String> {
    let Some((family, app)) = id.split_once('!') else { return vec![] };
    let package = family.rsplit_once('_').map_or(family, |f| f.0);
    // The name of the package begins with the publisher
    let own = [package.split_once('.').map_or(package, |p| p.1), app];
    let mut v: Vec<String> = vec![];
    // Windows keeps several of its own apps in a "Client"
    for name in own.into_iter().filter(|n| *n != "App" && !n.starts_with("Client.")) {
        let new = RENAMED.iter().find(|r| name.ends_with(r.0)).map(|r| r.1.to_string());
        let mut words = String::new();
        for c in name.chars() {
            if c == '.' || c.is_uppercase() && words.ends_with(char::is_lowercase) {
                words.push(' ');
            }
            words.extend((c != '.').then_some(c));
        }
        let short = ["Windows ", "Microsoft ", "Bing "].iter().find_map(|p| words.strip_prefix(p)).map(String::from);
        for n in new.into_iter().chain(short).chain([words]) {
            if !v.contains(&n) {
                v.push(n);
            }
        }
    }
    v
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => ("Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `example.com/x` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    if ["https://", "http://"].iter().any(|s| q.get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s))) {
        return (q.len() > 10).then(|| q.to_string());
    }
    let host = q.split(['/', '?', '#']).next()?;
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    let known = ["com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs"];
    (host.contains('.') && !host.starts_with('.') && !host.contains('@') && port.parse::<u16>().is_ok() && known.contains(&tld.as_str())).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn typing_errors_are_forgiven() {
        let nearest = |q: &str| {
            let apps = ["Notepad", "Notepad++", "Google Chrome", "Calculator", "Character Map", "File Explorer", "Sticky Notes", "Visual Studio Code", "Word", "メモ帳"];
            apps.iter().filter_map(|n| typos(q, n).map(|e| (e, *n))).min_by_key(|x| x.0).map(|x| x.1)
        };
        for (typed, meant) in [
            ("notpead", "Notepad"),
            ("ontepad", "Notepad"),
            ("nptepad", "Notepad"),
            ("notepadd", "Notepad"),
            ("chorme", "Google Chrome"),
            ("calcualter", "Calculator"),
            ("exploerr", "File Explorer"),
            ("stickynots", "Sticky Notes"),
            ("vusual studoi", "Visual Studio Code"),
            ("wrod", "Word"),
        ] {
            assert_eq!(nearest(typed), Some(meant), "{typed}");
        }
        // Too short, too far off, or another word
        for q in ["wdr", "ward", "nitep", "noteworthy", "motepad", "word processor", "explain", "", "  "] {
            assert_eq!(nearest(q), None, "{q}");
        }
        let count = |q: &str, name: &str| typos(q, name).unwrap();
        assert_eq!((count("notepad", "Notepad"), count("notpead", "Notepad"), count("calcualter", "Calculator")), (0, 1, 2));
        assert_eq!((count("rdme", "README.md"), count("reprot 2027", "Report 2027.pdf")), (2, 1));
    }
    #[test]
    fn a_typing_error_fits_one_of_the_patterns() {
        fn fits(p: &[char], n: &[char]) -> bool {
            match p {
                [] => n.is_empty(),
                ['*', p @ ..] => (0..=n.len()).any(|i| fits(p, &n[i..])),
                ['?', p @ ..] => !n.is_empty() && fits(p, &n[1..]),
                [c, p @ ..] => n.first() == Some(c) && fits(p, &n[1..]),
            }
        }
        let found = |typed: &str, name: &str| {
            let name: Vec<char> = name.chars().collect();
            patterns(typed).iter().any(|p| fits(&p.chars().collect::<Vec<_>>(), &name))
        };
        for typed in ["reprot", "erport", "repport", "repot", "repprt", "reportt", "teh report"] {
            assert!(typed.split(' ').all(|w| w.len() < 4 || found(w, "the report.docx")), "{typed}");
        }
        for (typed, name) in [("chagelog", "changelog.md"), ("invioce", "my invoice 7.pdf"), ("tset", "test.txt"), ("invoicf", "invoice"), ("lisst", "list")] {
            assert!(found(typed, name), "{typed}");
        }
        assert!(!found("report", "repeat.txt") && patterns("abc").is_empty());
        assert!((4..30).all(|n| patterns(&"abcdefghijklmnopqrstuvwxyzabcd"[..n]).len() < 2 * n + 10));
    }
    #[test]
    fn apps_from_the_store_have_english_names_too() {
        assert_eq!(inner_names("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"), ["Notepad", "Windows Notepad"]);
        assert_eq!(inner_names("Microsoft.YourPhone_8wekyb3d8bbwe!App"), ["Phone Link", "Your Phone"]);
        assert_eq!(inner_names("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), ["Media Player", "Zune Music", "Microsoft Zune Music"]);
        assert_eq!(inner_names("Microsoft.BingNews_8wekyb3d8bbwe!AppexNews"), ["News", "Bing News", "Appex News"]);
        assert_eq!(inner_names("MicrosoftWindows.Client.CBS_cw5n1h2txyewy!WindowsBackup"), ["Backup", "Windows Backup"]);
        assert_eq!(inner_names("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel")[0], "Settings");
        assert_eq!(inner_names("MSTeams_8wekyb3d8bbwe!MSTeams"), ["MSTeams"]);
        assert!(inner_names("Microsoft.Windows.Explorer").is_empty());
    }
    #[test]
    fn kana_and_wide_letters_are_all_the_same() {
        assert_eq!(score("えくすぷろーらー", "エクスプローラー"), score("エクスプローラー", "エクスプローラー"));
        assert_eq!(score("ｎｏｔｅ", "Notepad"), score("note", "Notepad"));
        assert_eq!(typos("エクスプロラーー", "エクスプローラー"), Some(1));
    }
    #[test]
    fn chinese_characters_in_names() {
        assert!(["設定", "画面の拡大", "QQ音乐", "𠮷野家"].iter().all(|n| n.contains(chinese)));
        assert!(!["Notepad", "メモ", "설정", "Źródło", "…"].iter().any(|n| n.contains(chinese)));
    }
    #[test]
    fn accents_need_not_be_typed() {
        for (typed, name) in
            [("priklad", "Příklad"), ("tazky", "Ťažký"), ("dabel", "Ďábel"), ("lubica", "Ľubica"), ("erzsebet furdo", "Erzsébet Fürdő"), ("stiri tari", "Știri Țări"), ("dorde", "Đorđe")]
        {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        assert_eq!(as_url("hello world.com"), None);
        for q in ["GITHUB.COM", "example.com:8443/x", "example.com?q=a.b", "example.com#top"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        assert_eq!(as_url("HTTPS://Example.com").as_deref(), Some("HTTPS://Example.com"));
        for q in ["ola@example.com", "example.com:x", "example.com:", "example.com:99999", "notes.txt?a.com", ".com:80", "https://"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
}
