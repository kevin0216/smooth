//! what search can be told to do with the words, instead of looking through everything it knows
use crate::i18n::tr;
use crate::search::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Calculator,
    Dictionary,
    Files,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::Calculator, Tool::Dictionary, Tool::Files];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Calculator => tr("Calculator"),
            Tool::Dictionary => tr("Dictionary"),
            Tool::Files => tr("Files"),
        }
    }
    /// what a text begins with to use it
    pub fn key(self) -> &'static str {
        match self {
            Tool::Calculator => "=",
            Tool::Dictionary => "define",
            Tool::Files => "?",
        }
    }
    /// words that do the same, those that need a colon last: files are searched for in the web too, and `file explorer` is an app
    fn words(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            Tool::Calculator => (&["calc"], &["calculator"]),
            Tool::Dictionary => (&["define", "dict"], &["dictionary"]),
            Tool::Files => (&[], &["file", "files", "find"]),
        }
    }
    /// the text that uses it for `what`
    pub fn with(self, what: &str) -> String {
        format!("{} {what}", self.key())
    }
    /// what a text that uses it is about
    fn given(self, text: &str) -> Option<&str> {
        if let Some(rest) = after(text, self.key()).filter(|_| self != Tool::Dictionary) {
            return Some(rest);
        }
        let (words, named) = self.words();
        let spaced = words.iter().filter_map(|w| after(text, w)).find(|rest| rest.starts_with(char::is_whitespace));
        let colon = || words.iter().chain(named).chain([&self.name()]).filter_map(|w| after(text, w)).find_map(|rest| rest.trim_start().strip_prefix([':', '：']));
        spaced.or_else(colon)
    }
}

/// what follows a word at the beginning of a text, whatever its letters look like
fn after<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let mut rest = text.chars();
    word.chars().all(|w| rest.next().is_some_and(|c| fold(c) == fold(w))).then_some(rest.as_str())
}

/// The tool a text begins with, and what it is given: `= 2+2`, `define harbour`, `? report`
pub fn tool(text: &str) -> Option<(Tool, &str)> {
    let text = text.trim_start();
    Tool::ALL.into_iter().find_map(|t| Some((t, t.given(text)?.trim())))
}

/// can it be looked up in a dictionary?
pub fn is_word(s: &str) -> bool {
    let (words, letters) = (s.split_whitespace().count(), s.chars().filter(|c| c.is_alphabetic()).count());
    let one_sign = || s.chars().any(crate::search::chinese);
    (1..=3).contains(&words) && s.chars().count() <= 60 && (letters > 1 || one_sign()) && s.chars().all(|c| c.is_alphabetic() || c.is_whitespace() || "-'’.".contains(c))
}

/// names of files that are looked for: every word is somewhere in them, or they follow a pattern such as `*.pdf`
pub struct Names(Vec<Vec<char>>);

impl Names {
    pub fn new(words: &str) -> Names {
        Names(words.split_whitespace().map(|w| w.chars().map(fold).collect()).collect())
    }
    pub fn fits(&self, name: &str) -> bool {
        let name: Vec<char> = name.chars().map(fold).collect();
        self.0.iter().all(|w| if w.contains(&'*') || w.contains(&'?') { like(w, &name) } else { name.windows(w.len()).any(|n| n == w) })
    }
}
/// `*` stands for any letters, `?` for one
fn like(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => (p, n) = (p + 1, n + 1),
            // The last star takes one more
            _ => match &mut star {
                Some((at, from)) => {
                    *from += 1;
                    (p, n) = (*at + 1, *from);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{known, set_language, tests::alone};
    use Tool::*;

    #[test]
    fn a_text_says_which_tool_it_wants() {
        let _g = alone();
        set_language("en");
        for (text, t, what) in [
            ("= 2+2", Calculator, "2+2"),
            ("=2+2", Calculator, "2+2"),
            ("＝２＋２", Calculator, "２＋２"),
            ("calc 15% of 80", Calculator, "15% of 80"),
            ("define harbour", Dictionary, "harbour"),
            ("Define  Ice cream ", Dictionary, "Ice cream"),
            ("define:harbour", Dictionary, "harbour"),
            ("dict 猫", Dictionary, "猫"),
            ("define　猫", Dictionary, "猫"),
            ("? report", Files, "report"),
            ("？報告書", Files, "報告書"),
            ("file: *.pdf", Files, "*.pdf"),
            ("Files:report 2026", Files, "report 2026"),
        ] {
            assert_eq!(tool(text), Some((t, what)), "{text}");
        }
        // Not chosen yet what it is about
        assert_eq!([tool("="), tool("define "), tool("?")], [Some((Calculator, "")), Some((Dictionary, "")), Some((Files, ""))]);
        for text in ["", "define", "defined", "calculator", "file explorer", "files", "find my keys", "dictionary online", "2+2=", "what is this?"] {
            assert_eq!(tool(text), None, "{text}");
        }
        for t in Tool::ALL {
            assert_eq!(tool(&t.with("a b")), Some((t, "a b")));
        }
    }
    #[test]
    fn its_name_is_understood_in_the_language_in_use() {
        let _g = alone();
        assert!(["Calculator", "Dictionary", "Files"].iter().all(|n| known(n)));
        for (language, text) in [("ja", "辞書：猫"), ("de", "wörterbuch: 猫"), ("zh-tw", "字典:猫"), ("ru", "Словарь: 猫")] {
            set_language(language);
            assert_eq!(tool(text), Some((Dictionary, "猫")), "{language}");
        }
        set_language("en");
        assert_eq!(tool("辞書：猫"), None);
    }
    #[test]
    fn words_for_the_dictionary() {
        for w in ["harbour", "ice cream", "猫", "お茶", "don't", "Haus", "well-being", "кот"] {
            assert!(is_word(w), "{w}");
        }
        for w in ["", "a", "42", "rust-lang.org/x", "how tall is it", "2+2", "x64", r"C:\Users"] {
            assert!(!is_word(w), "{w}");
        }
    }
    #[test]
    fn names_fit_words_and_patterns() {
        let fits = |words: &str, name: &str| Names::new(words).fits(name);
        for (words, name) in [
            ("report", "Annual Report.pdf"),
            ("pdf report", "Annual Report.pdf"),
            ("*.pdf", "Annual Report.PDF"),
            ("rep*.do?x", "report.docx"),
            ("*", "x"),
            ("uber", "Über uns.txt"),
            ("さくら", "サクラ.png"),
            ("report *.pdf", "Annual Report.pdf"),
        ] {
            assert!(fits(words, name), "{words} in {name}");
        }
        for (words, name) in [("reports", "Report.pdf"), ("*.pdf", "report.pdf.txt"), ("rep?.txt", "rep.txt"), ("report 2025", "Report 2026.pdf"), ("*a*b*c", "abcd")] {
            assert!(!fits(words, name), "{words} in {name}");
        }
        assert!(like(&"*a".repeat(40).chars().collect::<Vec<_>>(), &"a".repeat(200).chars().collect::<Vec<_>>()));
    }
}
