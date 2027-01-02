//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.

/// is it a Chinese character, which many Japanese names have as well?
pub fn chinese(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}
pub fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' | 'ā' | 'ả' | 'ạ' => 'a',
        'ằ' | 'ẳ' | 'ẵ' | 'ắ' | 'ặ' | 'ầ' | 'ẩ' | 'ẫ' | 'ấ' | 'ậ' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' | 'ē' | 'ė' | 'ẻ' | 'ẽ' | 'ẹ' | 'ề' | 'ể' | 'ễ' | 'ế' | 'ệ' => 'e',
        'ğ' | 'ģ' => 'g',
        'í' | 'ì' | 'î' | 'ï' | 'ı' | 'ī' | 'į' | 'ỉ' | 'ĩ' | 'ị' => 'i',
        'ķ' => 'k',
        'ł' | 'ľ' | 'ĺ' | 'ļ' => 'l',
        'ń' | 'ñ' | 'ň' | 'ņ' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ő' | 'ỏ' | 'ọ' => 'o',
        'ồ' | 'ổ' | 'ỗ' | 'ố' | 'ộ' | 'ơ' | 'ờ' | 'ở' | 'ỡ' | 'ớ' | 'ợ' => 'o',
        'ř' | 'ŕ' => 'r',
        'ś' | 'š' | 'ß' | 'ș' | 'ş' => 's',
        'ť' | 'ț' | 'ţ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' | 'ū' | 'ų' | 'ủ' | 'ũ' | 'ụ' => 'u',
        'ư' | 'ừ' | 'ử' | 'ữ' | 'ứ' | 'ự' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
        'ё' => 'е',
        'ά' => 'α',
        'έ' => 'ε',
        'ή' => 'η',
        'ί' | 'ϊ' | 'ΐ' => 'ι',
        'ό' => 'ο',
        'ύ' | 'ϋ' | 'ΰ' => 'υ',
        'ώ' => 'ω',
        'ς' => 'σ',
        // Arabic is typed without the signs on its letters, and a Persian keyboard has two letters of its own.
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ي' | 'ى' | 'ئ' => 'ی',
        'ك' => 'ک',
        'ة' => 'ه',
        'ؤ' => 'و',
        '\u{660}'..='\u{669}' | '\u{6f0}'..='\u{6f9}' => (b'0' + (c as u32 & 15) as u8) as char,
        // Letters of full width, and katakana as hiragana
        c @ '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        c @ '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        c => c,
    }
}

/// Letters that stand for two are written out: `Straße` has the ones of `Strasse`.
fn both(c: char) -> Option<[char; 2]> {
    Some(match c {
        'ß' | 'ẞ' => ['s', 's'],
        'æ' => ['a', 'e'],
        'Æ' => ['A', 'e'],
        'œ' => ['o', 'e'],
        'Œ' => ['O', 'e'],
        _ => return None,
    })
}
/// Some keyboards write an accent behind its letter, as a character of its own. So are the short vowels of Arabic, the line
/// that makes a word longer, and what keeps two Persian letters apart, which many leave out.
fn accent(c: &char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{200c}')
}
fn letters(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars().filter(|c| !accent(c)) {
        match both(c) {
            Some(two) => out.extend(two),
            None => out.push(c),
        }
    }
    out
}
/// A text the way it is compared: small letters without accents.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        // Most of it needs no looking up, and a long stretch of that is copied at once.
        let n = rest.bytes().position(|b| !b.is_ascii()).unwrap_or(rest.len());
        let at = out.len();
        out.push_str(&rest[..n]);
        out[at..].make_ascii_lowercase();
        rest = &rest[n..];
        let Some(c) = rest.chars().next() else { break };
        rest = &rest[c.len_utf8()..];
        match both(c) {
            _ if accent(&c) => {}
            Some(two) => out.extend(two.map(fold)),
            None => out.push(fold(c)),
        }
    }
    out
}

/// The same keys on the other layout, English for Russian and Russian for English: `вшысщкв` is `discord`.
pub fn other_layout(query: &str) -> Option<String> {
    const EN: &str = "`qwertyuiop[]asdfghjkl;',.zxcvbnm~QWERTYUIOP{}ASDFGHJKL:\"<>ZXCVBNM";
    const RU: &str = "ёйцукенгшщзхъфывапролджэбюячсмитьЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭБЮЯЧСМИТЬ";
    let mut typed = query.chars().filter(|c| c.is_alphabetic());
    let latin = typed.next()?.is_ascii();
    if typed.next().is_none() || query.contains(['/', '\\', '@']) || as_url(query).is_some() {
        return None;
    }
    let (from, to) = if latin { (EN, RU) } else { (RU, EN) };
    let same = |c: char| c.is_whitespace() || c.is_ascii_digit() || "-_!%*()=+".contains(c);
    query.chars().map(|c| if same(c) { Some(c) } else { from.chars().zip(to.chars()).find(|x| x.0 == c).map(|x| x.1) }).collect()
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere, each may have one slip.
pub fn score(query: &str, name: &str) -> Option<i32> {
    rank(query, name, true)
}
/// The same without slips: for what must not happen by mistake, and for long texts, where something always looks alike.
pub fn score_exact(query: &str, name: &str) -> Option<i32> {
    rank(query, name, false)
}
fn rank(query: &str, name: &str, slips: bool) -> Option<i32> {
    let word = |q: &[char], low: &[char], start: &dyn Fn(usize) -> bool| word_score(q, low, start).or_else(|| (slips && slipped(q, low, start)).then_some(80));
    every_word(query, name, word).map(|(s, long)| s - long / 4)
}
/// how many letters of `query` are wrong or missing if it stands for `name`. A word may have one typing error, a long
/// one two
pub fn typos(query: &str, name: &str) -> Option<i32> {
    let word = |q: &[char], low: &[char], start: &dyn Fn(usize) -> bool| {
        let there = low.windows(q.len()).any(|w| w == q);
        there.then_some(0).or_else(|| mistyped(q, low, start).into_iter().chain(skipped(q, low, start)).min())
    };
    every_word(query, name, word).map(|x| x.0)
}
/// what `how` says of each word of `query`, added up, and the length of the name
fn every_word(query: &str, name: &str, how: impl Fn(&[char], &[char], &dyn Fn(usize) -> bool) -> Option<i32>) -> Option<(i32, i32)> {
    let name = letters(name);
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        let q: Vec<char> = plain(word).chars().collect();
        if q.is_empty() {
            continue;
        }
        any = true;
        total += how(&q, &low, &start)?;
    }
    any.then_some((total, low.len() as i32))
}

/// Whether each word of `query` is somewhere in one of the texts.
pub fn mentions(query: &str, texts: &[&str]) -> bool {
    let texts: Vec<String> = texts.iter().map(|t| plain(t)).collect();
    query.split_whitespace().map(plain).all(|w| texts.iter().any(|t| t.contains(&w)))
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
    let initials = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]);
    if n >= 2 && initials.take(n).eq(q.iter().copied()) {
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

/// The first letter has to be right, and short words are taken at their word: that keeps the noise out. What is found
/// like this comes after everything that was typed right.
fn slipped(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> bool {
    q.len() >= 4 && (0..low.len()).any(|i| low[i] == q[0] && start(i) && slip(&q[1..], &low[i + 1..], true))
}
/// Whether `q` begins `name` but for one slip, if there is one to `spare`: a wrong letter, one too many,
/// one left out, or two the wrong way round.
fn slip(q: &[char], name: &[char], spare: bool) -> bool {
    match (q, name) {
        ([], _) => true,
        ([_], []) => spare,
        (_, []) => false,
        ([a, q @ ..], [b, name @ ..]) if a == b => slip(q, name, spare),
        _ if !spare => false,
        _ => {
            slip(&q[1..], &name[1..], false)
                || slip(&q[1..], name, false)
                || slip(q, &name[1..], false)
                || (q.len() > 1 && name.len() > 1 && q[0] == name[1] && q[1] == name[0] && slip(&q[2..], &name[2..], false))
        }
    }
}

/// An app by the file of its program, as people know it from elsewhere: `cmd`, `regedit`, `services.msc`. What only starts
/// other programs says nothing about the app.
pub fn program_score(query: &str, target: &str) -> Option<i32> {
    const STARTERS: [&str; 11] = ["update", "launcher", "rundll32", "msiexec", "java", "javaw", "wscript", "cscript", "conhost", "chrome_proxy", "msedge_proxy"];
    let file = target.rsplit(['\\', '/']).next()?;
    let (name, end) = file.rsplit_once('.')?;
    let one_of = |all: &[&str], s: &str| all.iter().any(|a| s.eq_ignore_ascii_case(a));
    if !one_of(&["exe", "msc", "cpl"], end) || one_of(&STARTERS, name) {
        return None;
    }
    if one_of(&[name, file], query) {
        return Some(1000);
    }
    (query.len() > 1 && file.get(..query.len()).is_some_and(|f| f.eq_ignore_ascii_case(query))).then_some(290)
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(char::is_whitespace)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => return Some(("Wikipedia", wikipedia(crate::i18n::language_code(), rest))),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

/// The one in the language on the screen. Both kinds of Chinese share one.
fn wikipedia(code: &str, what: &str) -> String {
    let language = code.split('-').next().unwrap_or(code);
    format!("https://{language}.wikipedia.org/w/index.php?search={}", encode(what))
}

pub fn encode(s: &str) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
    out
}

/// `example.com/x`, `localhost:3000` or `192.168.1.1` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    for scheme in ["https://", "http://"] {
        if q.get(..scheme.len()).is_some_and(|s| s.eq_ignore_ascii_case(scheme)) {
            // A local host can be just one letter. A path or query alone is not a host.
            let authority = q[scheme.len()..].split(['/', '?', '#']).next()?;
            let host = authority.rsplit('@').next()?;
            return (!host.is_empty() && !host.starts_with(':')).then(|| q.to_string());
        }
    }
    let host = q.split(['/', '?', '#']).next()?;
    if let Some(rest) = host.strip_prefix('[') {
        if rest.contains('%') {
            return None;
        }
        let ip = if let Some(address) = rest.strip_suffix(']') { address.parse::<std::net::Ipv6Addr>().ok()? } else { *host.parse::<std::net::SocketAddrV6>().ok()?.ip() };
        let near = ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local();
        return Some(format!("{}://{q}", if near { "http" } else { "https" }));
    }
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    port.parse::<u16>().ok()?;
    // Things on this PC or in the house seldom have a certificate.
    if host.eq_ignore_ascii_case("localhost") {
        return Some(format!("http://{q}"));
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        let near = ip.is_loopback() || ip.is_private() || ip.is_link_local();
        return Some(format!("{}://{q}", if near { "http" } else { "https" }));
    }
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    // Besides these the countries that speak a language of the interface, but not `py`, `do` and `md`: those are files.
    let known = [
        "com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs", "ar", "at", "au", "bd", "be", "bg", "bo", "br", "by", "ca", "ch",
        "cl", "cn", "cr", "cu", "cz", "dk", "ec", "ee", "es", "fi", "fr", "gh", "gr", "gt", "hk", "hn", "hr", "hu", "id", "ie", "in", "it", "jp", "ke", "kr", "kz", "lt", "lu", "lv", "mx", "ng", "ni",
        "nl", "no", "nz", "pa", "pe", "pt", "ro", "ru", "se", "si", "sk", "sv", "th", "tr", "tw", "ua", "us", "uy", "ve", "vn", "za",
    ];
    (host.contains('.') && !host.starts_with('.') && !host.contains('@') && known.contains(&tld.as_str())).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn settings_are_found_by_any_of_their_texts() {
        let row = ["Automatyczne ukrywanie", "Hide by itself", "Dotknij krawędzi"];
        assert!(["ukryw", "HIDE", "krawedzi hide", " "].iter().all(|q| mentions(q, &row)));
        assert!(!mentions("hide clock", &row));
        for (typed, text) in [("grösse", "Größe"), ("grosse", "Größe"), ("schliessen", "Fenster schließen"), ("größe", "Groesse, Grösse"), ("kich thuoc", "Ki\u{301}ch thu\u{31b}o\u{301}c")] {
            assert!(mentions(typed, &[text]), "{typed}");
        }
    }
    #[test]
    fn plain_letters_around_accents_are_copied_as_they_are() {
        for (text, small) in [("", ""), ("ABC xyz 1!", "abc xyz 1!"), ("éABCÉ", "eabce"), ("Straße IN Łódź\n", "strasse in lodz\n"), ("E\u{301}A\u{301}", "ea"), ("日本GO", "日本go")] {
            assert_eq!(plain(text), small);
        }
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
    fn letters_that_stand_for_two() {
        for (query, name) in [("strasse", "Hauptstraße"), ("straße", "Strasse"), ("aeroskobing", "Ærøskøbing"), ("coeur", "Cœur"), ("STRASSE", "STRAẞE")] {
            assert!(score(query, name).is_some_and(|s| s >= 260), "{query}");
        }
    }
    #[test]
    fn every_language_can_be_typed_plainly() {
        // Turkish, Vietnamese, Russian, Latvian, Lithuanian and Greek.
        for (typed, name) in [
            ("dogrulama", "Doğrulama"),
            ("isik", "Işık"),
            ("duvar kagidi", "Duvar kâğıdı"),
            ("istanbul", "İstanbul"),
            ("cai dat", "Cài đặt"),
            ("trinh duyet", "Trình duyệt"),
            ("dieu khien", "Điều khiển"),
            ("елка", "Ёлка"),
            ("isinajumtaustini", "Īsinājumtaustiņi"),
            ("irenginiu tvarkytuve", "Įrenginių tvarkytuvė"),
            ("ηχοσ", "Ήχος"),
            ("ρολοι", "Ρολόι"),
            ("الاعدادات", "الإعدادات"),
            ("نافذه", "نافذة"),
            ("مؤقت", "مُؤقّت"),
            ("پیشنمایش", "پيش\u{200c}نمايش"),
            ("ويندوز 11", "ویندوز ۱۱"),
        ] {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
        // All the vowels of Vietnamese, with every tone.
        for (plain, marked) in [('a', "àảãáạăằẳẵắặâầẩẫấậ"), ('e', "èẻẽéẹêềểễếệ"), ('i', "ìỉĩíị"), ('o', "òỏõóọôồổỗốộơờởỡớợ"), ('u', "ùủũúụưừửữứự"), ('y', "ỳỷỹýỵ")]
        {
            for c in marked.chars().chain(marked.to_uppercase().chars()) {
                assert_eq!(fold(c), plain, "{c}");
            }
        }
    }
    #[test]
    fn an_accent_can_be_a_character_of_its_own() {
        assert_eq!(score("Ca\u{300}i \u{111}a\u{323}\u{306}t", "Cài đặt"), score("Cài đặt", "Cài đặt"));
        assert_eq!(score("cafe", "Cafe\u{301}"), score("cafe", "Café"));
        assert_eq!(score("\u{300}", "Cài đặt"), None, "nothing but an accent");
    }
    #[test]
    fn a_slip_of_the_fingers_still_finds_it() {
        let apps = ["Google Chrome", "Discord", "Spotify", "Notepad", "Visual Studio Code"];
        // Two the wrong way round, a wrong one, one too many, one left out.
        for typed in ["chorme", "chrime", "chroome", "chome"] {
            assert_eq!(best(typed, &apps), Some("Google Chrome"), "{typed}");
        }
        assert_eq!(best("sptify", &apps), Some("Spotify"));
        assert_eq!(best("studoi", &apps), Some("Visual Studio Code"));
        // Typed right always wins, two slips are one too many, and short words are taken at their word.
        assert!(score("note", "Notepad") > score("nite", "Notepad"));
        assert_eq!((best("chorem", &apps), best("dsi", &apps), best("xhrome", &apps)), (None, None, None));
        assert_eq!((score_exact("chorme", "Google Chrome"), score_exact("chrome", "Google Chrome")), (None, score("chrome", "Google Chrome")));
    }
    #[test]
    fn explicit_urls_need_a_host_instead_of_a_minimum_length() {
        for q in ["http://pi", "HTTPS://nas", "http://x/a", "https://[::1]:8443/"] {
            assert_eq!(as_url(q).as_deref(), Some(q));
        }
        for q in ["http:///folder", "https://?query", "http://#anchor", "http://:8080", "https://user@/path"] {
            assert_eq!(as_url(q), None, "{q}");
        }
    }
    #[test]
    fn programs_go_by_their_files() {
        let cmd = r"C:\Windows\System32\cmd.exe";
        assert_eq!([program_score("cmd", cmd), program_score("CMD.EXE", cmd), program_score("cm", cmd)], [Some(1000), Some(1000), Some(290)]);
        assert_eq!(program_score("services.msc", r"C:\Windows\system32\services.msc"), Some(1000));
        for (q, target) in
            [("windows", cmd), ("md", cmd), ("c", cmd), ("żółw", cmd), ("update", r"C:\Chat\Update.exe"), ("chrome", r"C:\Chrome\chrome_proxy.exe"), ("notes", r"C:\notes.txt"), ("x", "")]
        {
            assert_eq!(program_score(q, target), None, "{q}");
        }
    }
    #[test]
    fn the_other_layout_has_the_same_keys() {
        for (en, ru) in [("ghbdtn!", "привет!"), (",kjryjn", "блокнот"), ("Discord", "Вшысщкв"), ("Yo 42", "Нщ 42"), ("`;", "ёж")] {
            assert_eq!(other_layout(ru).as_deref(), Some(en));
        }
        assert_eq!(other_layout(",kjryjn").as_deref(), Some("блокнот"));
        for q in ["x", "42", "app тест", "rust-lang.org", "https://example.com", "Łódź"] {
            assert_eq!(other_layout(q), None, "{q}");
        }
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        for q in ["localhost", "LocalHost:3000/app", "127.0.0.1:8080", "192.168.1.1", "10.0.0.2/admin", "[::1]:3000/app", "[fd00::1]/admin", "[fe80::1]"] {
            assert_eq!(as_url(q), Some(format!("http://{q}")), "{q}");
        }
        assert_eq!(as_url("1.1.1.1").as_deref(), Some("https://1.1.1.1"));
        assert_eq!(as_url("[2001:db8::1]:8443").as_deref(), Some("https://[2001:db8::1]:8443"));
        for q in ["[::1", "[::1]:99999", "[::1]x", "[::1]:+80", "[fe80::1%3]:80", "[]", "::1", "1.2.3", "300.1.1.1", "192.168.1.1:x", "localhost.txt"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(as_url("hello world.com"), None);
        for q in ["GITHUB.COM", "example.com:8443/x", "example.com?q=a.b", "example.com#top"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        assert_eq!(as_url("HTTPS://Example.com").as_deref(), Some("HTTPS://Example.com"));
        for q in ["ola@example.com", "example.com:x", "example.com:", "example.com:99999", "notes.txt?a.com", ".com:80", "https://"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(["en", "pl", "zh-tw"].map(|l| wikipedia(l, "a b")), ["en", "pl", "zh"].map(|l| format!("https://{l}.wikipedia.org/w/index.php?search=a%20b")));
        for q in ["sat.gob.mx", "mercadolibre.com.mx/ofertas", "rae.es", "allegro.cz", "www.gov.br", "amazon.nl", "svt.se", "abc.net.au", "canada.ca", "gov.ie/en", "amazon.in"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        for q in ["main.py", "run.sh", "README.md", "a.mxl"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("A-z_0.~ +&/%"), "A-z_0.~%20%2B%26%2F%25");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
    #[test]
    fn shortcuts_accept_pasted_whitespace_and_full_width_spaces() {
        for q in ["yt\tlo fi", "yt\u{3000}lo fi", "yt\u{a0} lo fi"] {
            assert_eq!(shortcut(q), shortcut("yt lo fi"), "{q}");
        }
        assert_eq!(shortcut("yt\t "), None);
        assert_eq!(shortcut("ytlo fi"), None);
    }
}
