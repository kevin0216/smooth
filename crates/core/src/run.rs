//! commands and paths typed into search or into the Run box, understood as in that of Windows
use crate::search::{fold, typos};

/// how files end that are started like programs
pub const PROGRAMS: [&str; 5] = [".exe", ".msc", ".bat", ".cmd", ".cpl"];

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    /// `notepad.exe`, `regedit` or a path
    pub program: String,
    pub args: String,
}

/// the program and what it is given, as far as the text tells: whether there is such a program is another question
pub fn command(q: &str) -> Option<Command> {
    let q = q.trim();
    let (program, args) = match q.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?,
        // Without quotes there may be spaces in a path, but the end of a program can be told
        None => {
            let low = q.to_ascii_lowercase();
            let end = |e: &str| low.match_indices(e).map(|(i, _)| i + e.len()).find(|&i| q[i..].is_empty() || q[i..].starts_with(char::is_whitespace));
            match PROGRAMS.iter().filter_map(|e| end(e)).min() {
                Some(i) => q.split_at(i),
                None => q.split_once(char::is_whitespace).unwrap_or((q, "")),
            }
        }
    };
    (!program.is_empty()).then(|| Command { program: program.into(), args: args.trim().into() })
}
impl Command {
    /// is the program named in full?
    pub fn named(&self) -> bool {
        let p = self.program.to_ascii_lowercase();
        PROGRAMS.iter().any(|e| p.ends_with(e))
    }
    /// what the file may be called, in small letters. As in the Run box, only `.cpl` has to be typed
    pub fn files(&self) -> Vec<String> {
        let name = self.program.to_lowercase();
        if self.named() {
            return vec![name];
        }
        PROGRAMS[..4].iter().map(|end| format!("{name}{end}")).collect()
    }
    /// Does it go on like a command? "explorer.exe not working" is something to look for in the web
    pub fn plausible(&self) -> bool {
        self.args.split_whitespace().next().is_none_or(|a| {
            let file = a.rsplit_once('.').is_some_and(|(_, end)| end.starts_with(char::is_alphabetic));
            let address = a.split('.').count() == 4 && a.split('.').all(|n| n.parse::<u8>().is_ok());
            a.starts_with(['-', '/', '"', '%', '~', '.']) || a.contains(['\\', ':', '@']) || file || address
        })
    }
}

/// A path the way Windows wants it, if it looks like one: `C:`, `c:/users`, `\\server\share`, `%temp%`, `~` or `shell:startup`
pub fn path(q: &str) -> Option<String> {
    let q = q.trim();
    let q = q.strip_prefix('"').map_or(q, |r| r.strip_suffix('"').unwrap_or(r)).trim();
    let ends = |rest: &str| rest.is_empty() || rest.starts_with(['\\', '/']);
    if q.get(..6).is_some_and(|s| s.eq_ignore_ascii_case("shell:")) {
        return q[6..].starts_with(char::is_alphanumeric).then(|| format!("shell:{}", &q[6..]));
    }
    if let Some(rest) = q.strip_prefix('~').filter(|r| ends(r)) {
        return Some(format!("%USERPROFILE%{rest}").replace('/', "\\"));
    }
    let drive = q.starts_with(|c: char| c.is_ascii_alphabetic()) && q[1..].strip_prefix(':').is_some_and(ends);
    let server = q.strip_prefix(r"\\").is_some_and(|r| r.starts_with(char::is_alphanumeric));
    let variable = q.strip_prefix('%').and_then(|r| r.split_once('%')).is_some_and(|(name, rest)| !name.is_empty() && ends(rest));
    if drive {
        // Without the last sign it would be the folder that was used last on that disk
        let rest = if q.len() == 2 { "\\" } else { &q[2..] };
        return Some(format!("{}:{rest}", q[..1].to_uppercase()).replace('/', "\\"));
    }
    (server || variable).then(|| q.replace('/', "\\"))
}

/// is it an address that belongs to a program, such as `ms-settings:display` or `steam://open/games`?
pub fn address(q: &str) -> bool {
    q.split_once(':').is_some_and(|(kind, rest)| {
        let name = kind.len() > 1 && kind.starts_with(|c: char| c.is_ascii_alphabetic()) && kind.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        name && !rest.starts_with(char::is_whitespace) && !kind.eq_ignore_ascii_case("shell")
    })
}
/// If a path goes on after a folder: that folder as it was typed and the way Windows wants it, and the beginning of a name in it
pub fn inside(q: &str) -> Option<(&str, String, &str)> {
    let q = q.trim_start().trim_start_matches('"');
    let (folder, name) = q.split_at(q.rfind(['\\', '/'])? + 1);
    Some((folder, path(folder)?, name))
}

/// What was run before, the last one first. Windows remembers 26 commands, each under a letter, and a word of these letters
/// tells their order
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History(Vec<(char, String)>);
impl History {
    /// `order` is that word, and `under` knows what there is under a letter
    pub fn read(order: &str, under: impl Fn(char) -> Option<String>) -> Self {
        let mut v: Vec<(char, String)> = vec![];
        for c in order.chars().filter(char::is_ascii_lowercase) {
            if v.iter().all(|x| x.0 != c) {
                // The number behind it says how its window was shown
                v.extend(under(c).map(|s| (c, s.strip_suffix(r"\1").unwrap_or(&s).to_string())).filter(|x| !x.1.is_empty()));
            }
        }
        Self(v)
    }
    pub fn commands(self) -> Vec<String> {
        self.0.into_iter().map(|x| x.1).collect()
    }
    /// It was run, again or for the first time. Returns the letter it goes under
    pub fn add(&mut self, command: &str) -> char {
        let known = self.0.iter().position(|x| x.1.to_lowercase() == command.to_lowercase());
        let free = ('a'..='z').find(|c| self.0.iter().all(|x| x.0 != *c));
        let letter = match (known, free) {
            (Some(i), _) => self.0.remove(i).0,
            (None, Some(c)) => c,
            // The oldest one has to go
            _ => self.0.pop().map_or('a', |x| x.0),
        };
        self.0.insert(0, (letter, command.into()));
        letter
    }
    pub fn order(&self) -> String {
        self.0.iter().map(|x| x.0).collect()
    }
}

/// something in a folder
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub hidden: bool,
}
/// Why a line is offered
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// it was run before
    Before,
    /// the name of a program
    Program,
    /// it is in the folder that was typed, and may be one itself
    Inside(bool),
    /// the name of a program, but not the one that was typed
    Similar,
}
/// how many programs are offered, how many of them if none is called what was typed, and how many things in a folder
const MOST: usize = 6;
const SIMILAR: usize = 3;
const INSIDE: usize = 100;

/// What a line may be going to say, the likeliest first. Programs are only a guess: what was run before is offered instead if it
/// begins like this. `folder` is what there is in the one that `inside` tells
pub fn offers<'a>(typed: &str, before: &[String], programs: impl Iterator<Item = &'a str> + Clone, folder: &[Entry]) -> Vec<(String, Origin)> {
    let q: Vec<char> = typed.trim().chars().map(fold).collect();
    if q.is_empty() {
        return before.iter().map(|b| (b.clone(), Origin::Before)).collect();
    }
    let begins = |s: &str, q: &[char]| s.chars().map(fold).take(q.len()).eq(q.iter().copied());
    // Is there a word in it that begins like this? `.exe` is none
    let word = |s: &str| {
        let s: Vec<char> = s.chars().map(fold).collect();
        let end = |i: usize| s[i - 1] == '.' && s[i..].iter().find(|c| !c.is_alphanumeric()) != Some(&'.');
        s.windows(q.len()).enumerate().any(|(i, w)| i > 0 && w == q && !s[i - 1].is_alphanumeric() && !end(i))
    };
    let (first, rest): (Vec<_>, Vec<_>) = before.iter().partition(|b| begins(b, &q));
    let old = |b: &String| (b.clone(), Origin::Before);
    let mut v: Vec<_> = first.into_iter().map(old).collect();
    let others = rest.into_iter().filter(|b| word(b)).map(old);
    if let Some((so_far, _, name)) = inside(typed) {
        let name: Vec<char> = name.chars().map(fold).collect();
        for e in folder.iter().filter(|e| begins(&e.name, &name) && !(e.hidden && name.is_empty())).take(INSIDE) {
            let line = format!("{so_far}{}", e.name);
            if v.iter().all(|x| x.0.to_lowercase() != line.to_lowercase()) {
                v.push((line, Origin::Inside(e.folder)));
            }
        }
        v.extend(others);
        return v;
    }
    if v.is_empty() {
        // `.exe` is left out as long as nobody types it
        let short = |p: &str| p.strip_suffix(".exe").filter(|s| s.chars().count() >= q.len()).unwrap_or(p).to_string();
        let mut found: Vec<_> = programs.clone().filter(|p| begins(p, &q)).map(short).collect();
        found.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        v.extend(found.into_iter().take(MOST).map(|p| (p, Origin::Program)));
    }
    v.extend(others);
    let one = typed.trim();
    if v.is_empty() && !one.contains(char::is_whitespace) {
        // A few letters are in the middle of many names
        let near = |p: &'a str| Some((typos(one, p).filter(|n| *n > 0 || q.len() > 3)?, p.len(), p));
        let mut near: Vec<_> = programs.map(|p| p.strip_suffix(".exe").unwrap_or(p)).filter_map(near).collect();
        near.sort();
        v.extend(near.into_iter().take(SIMILAR).map(|p| (p.2.to_string(), Origin::Similar)));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_command_is_a_program_and_its_arguments() {
        let c = |q: &str| command(q).map(|c| (c.program.clone(), c.args.clone(), c.named(), c.plausible()));
        let is = |p: &str, a: &str, named, plausible| Some((p.to_string(), a.to_string(), named, plausible));
        assert_eq!(c("explorer.exe"), is("explorer.exe", "", true, true));
        assert_eq!(c(" Notepad.EXE  C:\\my list.txt "), is("Notepad.EXE", r"C:\my list.txt", true, true));
        assert_eq!(c("regedit"), is("regedit", "", false, true));
        assert_eq!(c(r"C:\Program Files\A b\c.exe /x"), is(r"C:\Program Files\A b\c.exe", "/x", true, true));
        assert_eq!(c(r#""C:\Program Files\c.exe" "a b""#), is(r"C:\Program Files\c.exe", "\"a b\"", true, true));
        assert_eq!(c("services.msc"), is("services.msc", "", true, true));
        assert_eq!(c("setup.exeter"), is("setup.exeter", "", false, true));
        assert!(["", "\"", "\"\""].iter().all(|q| command(q).is_none()));
        let files = |q: &str| command(q).unwrap().files();
        assert_eq!((files("Main.CPL"), files("Main")), (vec!["main.cpl".to_string()], ["main.exe", "main.msc", "main.bat", "main.cmd"].map(String::from).to_vec()));
    }
    #[test]
    fn questions_are_no_commands() {
        let plausible = |q: &str| command(q).unwrap().plausible();
        for q in ["ping example.com", "ping 1.1.1.1 -t", "shutdown /s /t 60", "code .", "ssh me@home", "python script.py", "explorer %temp%", "mstsc /v:pc"] {
            assert!(plausible(q), "{q}");
        }
        for q in ["explorer.exe not working", "svchost.exe 100% cpu", "python 3.13 download", "find my keys", "where is St. Louis", "print 3/4 inch"] {
            assert!(!plausible(q), "{q}");
        }
    }
    #[test]
    fn paths_as_people_type_them() {
        for (typed, meant) in [
            (r"C:\Users", r"C:\Users"),
            ("c:", r"C:\"),
            ("d:/Music/a b", r"D:\Music\a b"),
            (r#""C:\Program Files""#, r"C:\Program Files"),
            (r"\\server\share", r"\\server\share"),
            ("%AppData%/x", r"%AppData%\x"),
            ("~", "%USERPROFILE%"),
            ("~/Documents", r"%USERPROFILE%\Documents"),
            ("Shell:Startup", "shell:Startup"),
        ] {
            assert_eq!(path(typed).as_deref(), Some(meant), "{typed}");
        }
        for q in ["", "c: drive full", "C++", "cc:x", "https://a.b/c", "50% off", "%50 of%x", "~5 km", "shell: what is it", "shell:", r"\\", "/home", "ż:\\"] {
            assert_eq!(path(q), None, "{q}");
        }
    }
    #[test]
    fn addresses_of_programs_are_no_paths() {
        assert!(["ms-settings:display", "windowsdefender:", "steam://open/games", "mailto:me@example.com"].iter().all(|q| address(q)));
        assert!(["", "cmd", "C:", r"C:\Users", "shell:startup", "note: buy milk", "10:30", "::{20D04FE0}", "a b:c"].iter().all(|q| !address(q)));
    }
    #[test]
    fn a_path_goes_on_in_its_folder() {
        for (typed, folder, meant, name) in [
            (r"C:\Us", r"C:\", r"C:\", "Us"),
            (r"c:/Users/", "c:/Users/", r"C:\Users\", ""),
            (r"~\Doc", r"~\", r"%USERPROFILE%\", "Doc"),
            (r#""C:\Program Files\a b"#, r"C:\Program Files\", r"C:\Program Files\", "a b"),
            (r"\\server\share\x", r"\\server\share\", r"\\server\share\", "x"),
        ] {
            assert_eq!(inside(typed), Some((folder, meant.to_string(), name)), "{typed}");
        }
        assert!(["", "cmd", "C:", "cmd /k", "https://a.b/c", r"\Windows"].iter().all(|q| inside(q).is_none()));
    }

    fn history(all: &[(char, &str)], order: &str) -> History {
        History::read(order, |c| all.iter().find(|x| x.0 == c).map(|x| x.1.to_string()))
    }
    #[test]
    fn windows_remembers_commands_under_letters() {
        let kept = [('a', r"cmd\1"), ('b', r"C:\Users\1"), ('c', r"notepad\1"), ('d', "")];
        let mut h = history(&kept, "cadbxc");
        assert_eq!((h.order().as_str(), h.clone().commands()), ("cab", vec!["notepad".to_string(), "cmd".into(), r"C:\Users".into()]));
        // What is there already only moves to the front
        assert_eq!((h.add("CMD"), h.order().as_str()), ('a', "acb"));
        assert_eq!((h.add("calc"), h.order().as_str()), ('d', "dacb"));
        assert_eq!(h.commands()[..2], ["calc", "CMD"]);
        // Nothing yet
        assert_eq!((History::default().add("cmd"), history(&kept, "")), ('a', History::default()));
    }
    #[test]
    fn the_oldest_command_makes_room() {
        let mut h = History::default();
        let letters: String = (0..30).map(|i| h.add(&format!("ping {i}"))).collect();
        assert_eq!(letters, "abcdefghijklmnopqrstuvwxyzabcd");
        assert_eq!((h.order().len(), &h.order()[..5], &h.order()[25..]), (26, "dcbaz", "e"));
    }

    fn offered(typed: &str, before: &[&str]) -> Vec<(String, Origin)> {
        let entry = |name: &str, folder, hidden| Entry { name: name.into(), folder, hidden };
        let folder = [entry("ProgramData", true, true), entry("Users", true, false), entry("USB", true, false), entry("list.txt", false, false)];
        let programs = ["services.msc", "cmdkey.exe", "notepad.exe", "cmd.exe", "calc.exe", "cmstp.exe", "mspaint.exe"];
        offers(typed, &before.iter().map(|b| b.to_string()).collect::<Vec<_>>(), programs.into_iter(), &folder)
    }
    fn lines(typed: &str, before: &[&str]) -> Vec<String> {
        offered(typed, before).into_iter().map(|o| o.0).collect()
    }
    #[test]
    fn what_was_run_before_is_offered_first() {
        let before = ["control userpasswords2", "cmd", r"C:\Users\Public", "regedit"];
        assert_eq!(lines("", &before), before);
        assert_eq!(offered("cm", &before), [("cmd".to_string(), Origin::Before)]);
        assert_eq!(lines(" Users", &before), ["control userpasswords2", r"C:\Users\Public"].map(|b| b.to_string())[1..]);
        assert_eq!(lines("userp", &before), ["control userpasswords2"]);
        assert_eq!(lines("c", &before), ["control userpasswords2", "cmd", r"C:\Users\Public"]);
        // Programs are likelier than something in the middle, and an ending is no word at all
        let others = [r"D:\Notes and more", "calc.exe", "www.exeter.example"];
        assert_eq!(lines("not", &others), ["notepad", r"D:\Notes and more"]);
        assert_eq!(lines("exe", &others), ["www.exeter.example"]);
        // Written with an input method that is still on
        assert_eq!(lines("ｃｍ", &before), ["cmd"]);
        assert!(lines("", &[]).is_empty());
    }
    #[test]
    fn programs_are_offered_by_their_names() {
        assert_eq!(offered("cm", &["regedit"])[0], ("cmd".to_string(), Origin::Program));
        assert_eq!(lines("cm", &[]), ["cmd", "cmstp", "cmdkey"]);
        assert_eq!(lines("cmd.", &[]), ["cmd.exe"]);
        assert_eq!(lines("SERV", &[]), ["services.msc"]);
        for typed in ["notpead", "tepad"] {
            assert_eq!(offered(typed, &[]), [("notepad".to_string(), Origin::Similar)], "{typed}");
        }
        assert!(lines("pad", &[]).is_empty());
        assert!(lines("notepad readme", &[]).is_empty() && lines("qqqqq", &[]).is_empty());
    }
    #[test]
    fn a_folder_offers_what_is_in_it() {
        assert_eq!(offered(r"C:\u", &[]), [(r"C:\Users".to_string(), Origin::Inside(true)), (r"C:\USB".to_string(), Origin::Inside(true))]);
        assert_eq!(lines("~/", &[]), ["~/Users", "~/USB", "~/list.txt"], "what is hidden has to be named");
        assert_eq!(lines(r"C:\pro", &[]), [r"C:\ProgramData"]);
        assert_eq!(offered(r"c:\us", &[r"C:\Users"]), [(r"C:\Users".to_string(), Origin::Before), (r"c:\USB".to_string(), Origin::Inside(true))]);
    }
}
