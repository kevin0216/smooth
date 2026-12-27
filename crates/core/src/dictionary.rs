//! what Wiktionary says about a word. It explains words of all languages in English
use crate::search::encode;
use crate::toast::plain;
use serde_json::Value;
use std::cmp::Reverse;

#[derive(Clone, Debug, PartialEq)]
pub struct Meaning {
    /// the word itself, as the dictionary writes it
    pub word: String,
    /// what it is, such as `Noun`
    pub kind: String,
    pub language: String,
    pub text: String,
    /// a sentence with it, if there is one
    pub example: String,
    /// the word this one is only a form of, such as the plural, or another spelling
    pub form_of: String,
}

/// how a word may be written there: as it was typed, in small letters, or with a large one first as names are
pub fn spellings(word: &str) -> Vec<String> {
    let low = word.to_lowercase();
    let mut all = vec![word.to_string()];
    for s in [crate::i18n::capital(&low), low].into_iter().rev() {
        if !all.contains(&s) {
            all.push(s);
        }
    }
    all
}
fn address(word: &str) -> String {
    format!("https://en.wiktionary.org/api/rest_v1/page/definition/{}?redirect=true", encode(word))
}
/// the page with everything there is about it
pub fn page(word: &str) -> String {
    format!("https://en.wiktionary.org/wiki/{}", encode(&word.replace(' ', "_")))
}

/// at most this many of one kind, in a language that the user reads and in any other, and of all together
const SENSES: (usize, usize) = (8, 3);
const ALL: usize = 40;

/// Everything there is about a word, of which a form says little: the word it belongs to follows. `ask` brings what is at an
/// address, or nothing if there is no such page
pub fn explain<E>(word: &str, read: &[&str], mut ask: impl FnMut(&str) -> Result<Option<String>, E>) -> Result<Vec<Meaning>, E> {
    let mut all = vec![];
    for w in spellings(word) {
        if all.is_empty() {
            all = ask(&address(&w))?.map(|json| meanings(&w, &json, read)).unwrap_or_default();
        }
    }
    // Twice, as `harbours` is the plural of `harbour`, and that is `harbor` in another spelling
    let mut at = 0;
    for _ in 0..2 {
        let Some(first) = all.get(at).cloned() else { break };
        let own = all[at..].iter().take_while(|m| (&m.word, &m.language) == (&first.word, &first.language));
        let all_forms = own.clone().filter(|m| m.kind == first.kind).all(|m| !m.form_of.is_empty());
        at += own.count();
        if !all_forms || all.iter().any(|m| m.word == first.form_of) {
            break;
        }
        let Ok(Some(json)) = ask(&address(&first.form_of)) else { break };
        let more = meanings(&first.form_of, &json, read);
        all.splice(at..at, more.into_iter().filter(|m| m.language == first.language));
    }
    Ok(all)
}

/// The most likely ones first: those in the languages `read`, in that order, then languages that have more to say
fn meanings(word: &str, json: &str, read: &[&str]) -> Vec<Meaning> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let mut groups = vec![];
    for (code, words) in v.as_object().into_iter().flatten() {
        for w in words.as_array().into_iter().flatten() {
            let (language, kind) = (text(w, "language"), text(w, "partOfSpeech"));
            let mut senses: Vec<Meaning> = vec![];
            for d in w["definitions"].as_array().into_iter().flatten() {
                let html = d["definition"].as_str().unwrap_or_default();
                let text = words_of(html);
                if text.chars().any(char::is_alphanumeric) && !senses.iter().any(|m| m.text == text) {
                    let example = d["parsedExamples"][0]["example"].as_str().map(words_of).unwrap_or_default();
                    senses.push(Meaning { word: word.into(), kind: kind.clone(), language: language.clone(), text, example, form_of: form_of(html) });
                }
            }
            // Signs that belong to no language, such as codes, are rarely what is meant
            let place = if language == "Translingual" { None } else { Some(read.iter().position(|c| c == code)) };
            groups.push((place, language, senses));
        }
    }
    let size = |l: &str| groups.iter().filter(|g| g.1 == l).map(|g| g.2.len()).sum::<usize>();
    let rank: Vec<_> = groups.iter().map(|(place, l, _)| (place.is_none(), place.flatten().unwrap_or(usize::MAX), Reverse(size(l)), l.clone())).collect();
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|a, b| rank[*a].cmp(&rank[*b]));
    let some = |i: usize| {
        let (place, _, senses) = &groups[i];
        senses.iter().take(if place.flatten().is_some() { SENSES.0 } else { SENSES.1 }).cloned()
    };
    order.into_iter().flat_map(some).take(ALL).collect()
}

fn form_of(html: &str) -> String {
    let link = html.split_once("form-of-definition-link").and_then(|(_, s)| s.split_once("<a "));
    let Some((tag, _)) = link.and_then(|(_, s)| s.split_once('>')) else { return String::new() };
    let title = tag.split_once("title=\"").and_then(|(_, s)| s.split_once('"')).map(|(title, _)| plain(title)).unwrap_or_default();
    // Some have no page, or are about something else than a word
    if tag.contains("href=\"/wiki/") && !title.contains(':') {
        title
    } else {
        String::new()
    }
}
/// the text in a piece of HTML, up to a list in it: what is there has an entry of its own
fn words_of(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        let tag = &rest[i + 1..];
        if ["ol", "ul", "dl"].iter().any(|l| tag.strip_prefix(l).is_some_and(|t| t.starts_with(['>', ' ']))) {
            rest = "";
            break;
        }
        // Rules for how it looks are no text
        let end = if tag.starts_with("style") { "</style>" } else { ">" };
        rest = tag.find(end).map_or("", |e| &tag[e + end.len()..]);
    }
    let text = plain(&(out + rest).replace("&nbsp;", " "));
    let mut s = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for sign in [".", ",", ";", ":", ")"] {
        s = s.replace(&format!(" {sign}"), sign);
    }
    s.replace("( ", "(")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r##"{
      "de": [{"partOfSpeech": "Noun", "language": "German", "definitions": [{"definition": "<a href=\"/wiki/bear\">bear</a>"}, {"definition": "a strong man"}]}],
      "en": [
        {"partOfSpeech": "Symbol", "language": "Translingual", "definitions": [{"definition": "A code &amp; nothing else"}]},
        {"partOfSpeech": "Verb", "language": "English", "definitions": [
          {"definition": "To carry something.<ol><li>To carry it far.</li></ol>", "parsedExamples": [{"example": "They <b>bore</b> it&nbsp;well ."}], "examples": ["x"]},
          {"definition": "To carry it far."},
          {"definition": "<span class=\"usage-label-sense\"></span> <ol><li>Only a list</li></ol>"},
          {"definition": "To carry something ."}
        ]},
        {"partOfSpeech": "Noun", "language": "English", "definitions": [{"definition": "<style data-x=\"1\">.a > .b{color:red}</style> A large &lt;animal&gt; ( with fur )"}]}
      ],
      "other": [{"partOfSpeech": "Noun", "language": "Old Something", "definitions": [{"definition": "one"}, {"definition": "two"}, {"definition": "three"}, {"definition": "four"}]}]
    }"##;

    #[test]
    fn an_answer_becomes_a_list() {
        let v = meanings("bear", ANSWER, &["en"]);
        let short: Vec<_> = v.iter().map(|m| (m.language.as_str(), m.kind.as_str(), m.text.as_str())).collect();
        assert_eq!(
            short,
            [
                ("English", "Verb", "To carry something."),
                ("English", "Verb", "To carry it far."),
                ("English", "Noun", "A large <animal> (with fur)"),
                ("Old Something", "Noun", "one"),
                ("Old Something", "Noun", "two"),
                ("Old Something", "Noun", "three"),
                ("German", "Noun", "bear"),
                ("German", "Noun", "a strong man"),
                ("Translingual", "Symbol", "A code & nothing else"),
            ]
        );
        assert_eq!((v[0].example.as_str(), v[1].example.as_str()), ("They bore it well.", ""));
        // Whoever reads German finds that first
        assert_eq!(meanings("bear", ANSWER, &["de", "en"])[0].text, "bear");
    }
    #[test]
    fn anything_else_has_no_meaning() {
        for s in ["", "[]", "null", r#"{"status":404,"type":"Internal error"}"#, r#"{"en":[{"definitions":[{"definition":""},{}]}]}"#, "<html>"] {
            assert!(meanings("x", s, &["en"]).is_empty(), "{s}");
        }
        assert_eq!([words_of("a <b"), words_of("<style>x"), words_of("a<olive>b"), words_of("1 < 2")], ["a", "", "ab", "1"]);
    }
    #[test]
    fn a_form_is_followed_by_its_word() {
        let entry = |language: &str, kind: &str, texts: &[&str]| {
            let all: Vec<_> = texts.iter().map(|t| serde_json::json!({ "definition": t })).collect();
            serde_json::json!({ "partOfSpeech": kind, "language": language, "definitions": all })
        };
        let form = |of: &str| format!(r#"form of <span class="form-of-definition-link"><i><a rel="mw:WikiLink" href="/wiki/{of}#English" title="{of}">{of}</a></i></span>"#);
        let asked = std::cell::RefCell::new(vec![]);
        let look_up = |word: &str| {
            asked.borrow_mut().clear();
            let ask = |url: &str| {
                let word = url.rsplit('/').next().unwrap().trim_end_matches("?redirect=true").to_string();
                asked.borrow_mut().push(word.clone());
                let page = match word.as_str() {
                    "harbours" => serde_json::json!({ "en": [entry("English", "Noun", &[&form("harbour")])], "other": [entry("Old", "Noun", &["old"])] }),
                    "harbour" => serde_json::json!({ "en": [entry("English", "Noun", &[&form("harbor")]), entry("English", "Verb", &[&form("harbor")])] }),
                    "harbor" => serde_json::json!({ "en": [entry("English", "Noun", &["a place for ships"])], "de": [entry("German", "Noun", &["other"])] }),
                    "saw" => serde_json::json!({ "en": [entry("English", "Noun", &["a tool"]), entry("English", "Verb", &[&form("see")])] }),
                    "one" => serde_json::json!({ "en": [entry("English", "Noun", &[&form("two")])] }),
                    "two" => serde_json::json!({ "en": [entry("English", "Noun", &[&form("one")])] }),
                    "gone" => serde_json::json!({ "en": [entry("English", "Noun", &[&form("away")])] }),
                    "away" => return Err(()),
                    _ => return Ok(None),
                };
                Ok(Some(page.to_string()))
            };
            explain(word, &["en"], ask).map(|v| v.into_iter().map(|m| format!("{}: {}", m.word, m.text)).collect::<Vec<_>>())
        };
        assert_eq!(look_up("harbours").unwrap(), ["harbours: form of harbour", "harbour: form of harbor", "harbour: form of harbor", "harbor: a place for ships", "harbours: old"]);
        assert_eq!(look_up("saw").unwrap(), ["saw: a tool", "saw: form of see"]);
        assert_eq!(look_up("one").unwrap(), ["one: form of two", "two: form of one"]);
        // Better than nothing
        assert_eq!(look_up("gone").unwrap(), ["gone: form of away"]);
        assert_eq!((look_up("away"), look_up("Nothing")), (Err(()), Ok(vec![])));
        assert_eq!(*asked.borrow(), ["Nothing", "nothing"]);
    }
    #[test]
    fn a_word_may_be_written_in_other_ways() {
        assert_eq!(spellings("harbour"), ["harbour", "Harbour"]);
        assert_eq!(spellings("Harbour"), ["Harbour", "harbour"]);
        assert_eq!(spellings("HAUS"), ["HAUS", "haus", "Haus"]);
        assert_eq!(spellings("猫"), ["猫"]);
        assert_eq!(address("ice cream"), "https://en.wiktionary.org/api/rest_v1/page/definition/ice%20cream?redirect=true");
        assert_eq!([page("ice cream"), page("and/or")], ["https://en.wiktionary.org/wiki/ice_cream", "https://en.wiktionary.org/wiki/and%2For"]);
    }
}
