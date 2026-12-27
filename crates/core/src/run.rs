//! commands and paths typed into search, as into the Run box of Windows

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
}
