//! What happens in the repositories on this computer, from the logs Git keeps of its branches.
use crate::github::is_repo;

/// a remote on GitHub
#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub name: String,
    /// owner/name
    pub repo: String,
}

/// The settings in a file of Git: section, what it is about, key and value
fn settings(text: &str) -> impl Iterator<Item = (String, String, String, String)> + '_ {
    let (mut section, mut about) = (String::new(), String::new());
    text.lines().filter_map(move |l| {
        let l = l.trim();
        if let Some(head) = l.strip_prefix('[').and_then(|l| l.split_once(']')).map(|x| x.0) {
            let (s, a) = head.split_once(' ').unwrap_or((head, ""));
            (section, about) = (s.to_lowercase(), a.trim().trim_matches('"').replace("\\\"", "\"").replace("\\\\", "\\"));
            return None;
        }
        let (key, value) = l.split_once('=').filter(|_| !l.starts_with(['#', ';']))?;
        Some((section.clone(), about.clone(), key.trim().to_lowercase(), value.trim().trim_matches('"').to_string()))
    })
}
/// the remotes on GitHub, `origin` first
pub fn remotes(config: &str) -> Vec<Remote> {
    let mut all: Vec<Remote> = vec![];
    for (_, name, _, url) in settings(config).filter(|s| s.0 == "remote" && s.2 == "url") {
        if let Some(repo) = on_github(&url).filter(|_| is_name(&name) && all.iter().all(|r| r.name != name)) {
            all.push(Remote { name, repo });
        }
    }
    all.sort_by_key(|r| r.name != "origin");
    all
}
/// `owner/name` out of an address, whoever signs in with it
fn on_github(url: &str) -> Option<String> {
    let (ssh, rest) = url.split_once("://").map_or((true, url), |(scheme, rest)| (scheme == "ssh", rest));
    let end = rest.find('/').unwrap_or(rest.len());
    let from = rest[..end].rfind('@').map_or(0, |n| n + 1);
    let (host, path) = rest[from..].split_once(if ssh { &[':', '/'][..] } else { &['/'] })?;
    if !["github.com", "www.github.com", "ssh.github.com"].iter().any(|h| host.eq_ignore_ascii_case(h)) {
        return None;
    }
    // A port may stand in front
    let path = path.split_once('/').filter(|(port, rest)| rest.contains('/') && port.bytes().all(|b| b.is_ascii_digit())).map_or(path, |x| x.1);
    let path = path.trim_matches('/');
    Some(path.strip_suffix(".git").unwrap_or(path)).filter(|p| is_repo(p)).map(String::from)
}
/// what a branch is called where it is pushed to, if that was agreed on
pub fn upstream(config: &str, branch: &str) -> Option<String> {
    let merge = settings(config).find(|s| s.0 == "branch" && s.1 == branch && s.2 == "merge")?.3;
    merge.strip_prefix("refs/heads/").filter(|b| is_name(b)).map(String::from)
}
/// the branch a file `HEAD` stands for
pub fn branch(head: &str) -> Option<&str> {
    head.trim().strip_prefix("ref: refs/heads/").filter(|b| is_name(b))
}
/// whether branches and logs are kept in tables, which newer versions of Git can do and only Git itself reads
pub fn in_tables(config: &str) -> bool {
    settings(config).any(|s| s.0 == "extensions" && s.2 == "refstorage" && s.3.to_lowercase().starts_with("reftable"))
}
/// Whether these settings keep Git within this computer. There may be more of them in other files, and each of those files may be anywhere
pub fn stays_here(config: &str) -> bool {
    // A value can go on in the next line, and marks may stand anywhere in it
    let text = config.to_lowercase().replace('\r', "").replace("\\\n", "").replace('"', "").replace("\\\\", "/").replace('\\', "/");
    !text.contains("include") && text.match_indices("//").all(|(i, _)| text[..i].ends_with(':'))
}
/// whether Git allows such a name. It becomes part of a path, which must not lead elsewhere
fn is_name(s: &str) -> bool {
    let bad = |c: char| c.is_control() || " \\:~^?*[".contains(c);
    !s.is_empty() && !s.contains(bad) && s.split('/').all(|p| !p.is_empty() && !p.starts_with('.') && !p.contains(".."))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Commit,
    Push,
}
/// what one line of a log tells
fn step(line: &str) -> Option<Step> {
    let what = line.split_once('\t')?.1;
    match what.split(':').next()? {
        "update by push" => Some(Step::Push),
        // Another version of the last one is none more
        "commit" | "commit (initial)" | "commit (merge)" | "commit (cherry-pick)" | "cherry-pick" | "revert" | "am" => Some(Step::Commit),
        m if m.starts_with("merge ") && what.contains(": Merge made by") => Some(Step::Commit),
        _ => None,
    }
}
fn time(line: &str) -> Option<i64> {
    line.split('\t').next()?.rsplit(' ').nth(1)?.parse().ok()
}

/// what a log was like when it was last looked at
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Seen {
    #[default]
    Never,
    Missing,
    /// its last line
    Until(String),
}
impl Seen {
    /// What has happened since then. In a log nobody has looked at before, what is not older than `since` counts
    pub fn news(&mut self, log: &str, since: i64) -> Vec<Step> {
        // The last line may still be on its way
        let log = &log[..log.rfind('\n').map_or(0, |n| n + 1)];
        let lines: Vec<&str> = log.lines().filter(|l| !l.is_empty()).collect();
        let from = match self {
            Seen::Never => lines.iter().rposition(|l| time(l).is_none_or(|t| t < since)).map_or(0, |n| n + 1),
            Seen::Missing => 0,
            // Git throws away old lines now and then, but never the last one
            Seen::Until(last) => lines.iter().rposition(|l| l == last).map_or(lines.len(), |n| n + 1),
        };
        *self = lines.last().map_or(Seen::Missing, |l| Seen::Until(l.to_string()));
        lines[from..].iter().filter_map(|l| step(l)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = git@github.com:ada/engine.git\n\tfetch = +refs/heads/*:refs/remotes/upstream/*\n\
        ; a note = here\n[Remote \"origin\"]\n\tURL = \"https://github.com/bob/engine\"\n\turl = https://github.com/bob/second\n[remote \"lab\"]\n\turl = https://gitlab.com/bob/engine.git\n\
        [branch \"fix/a\"]\n\tremote = origin\n\tmerge = refs/heads/bob/fix\n";

    #[test]
    fn remotes_on_github_are_found() {
        let r = |name: &str, repo: &str| Remote { name: name.into(), repo: repo.into() };
        assert_eq!(remotes(CONFIG), [r("origin", "bob/engine"), r("upstream", "ada/engine")]);
        assert_eq!([upstream(CONFIG, "fix/a").as_deref(), upstream(CONFIG, "main").as_deref()], [Some("bob/fix"), None]);
        assert!(remotes("").is_empty() && remotes("[remote\nurl=x\n]").is_empty());
    }
    #[test]
    fn the_settings_tell_how_branches_are_kept() {
        assert!(in_tables("[core]\n\trepositoryformatversion = 1\n[extensions]\n\trefStorage = reftable\n"));
        assert!(!in_tables(CONFIG) && !in_tables("[extensions]\n\trefstorage = files\n") && !in_tables("[remote \"reftable\"]\n\turl = reftable\n"));
    }
    #[test]
    fn settings_that_lead_elsewhere_are_noticed() {
        assert!(stays_here(CONFIG) && stays_here("") && stays_here("[core]\n\tworktree = \"C:/Users/ada/engine\"\n\thooksPath = C:\\\\hooks\n"));
        for bad in [
            "[include] path = ../more",
            "[IncludeIf \"gitdir:x\"]\npath = more",
            "[mailmap]\n\tfile = //server/share/x",
            "[mailmap]\n\tfile = \"\\\\\\\\server\\\\share\"",
            "[core]\n\tworktree = /\"/\"server/share",
            "[core]\r\n\tworktree = /\\\r\n/server/share",
            "[core]\n\tworktree = /\\\\server/share",
        ] {
            assert!(!stays_here(bad), "{bad}");
        }
    }
    #[test]
    fn an_address_of_github_can_look_like_this() {
        for url in [
            "https://github.com/ada/engine.git",
            "https://ada:gho_secret@github.com/ada/engine/",
            "http://www.github.com/ada/engine",
            "git@github.com:ada/engine.git",
            "github.com:ada/engine",
            "ssh://git@github.com/ada/engine.git",
            "ssh://git@ssh.github.com:443/ada/engine.git",
        ] {
            assert_eq!(on_github(url).as_deref(), Some("ada/engine"), "{url}");
        }
        for url in [
            "https://gitlab.com/ada/engine",
            "https://github.com.example.com/a/b",
            "https://example.com/github.com/a/b@github.com/c",
            "C:/github.com/a/b",
            "https://github.com/ada",
            "git@github.com:../x",
            "",
        ] {
            assert_eq!(on_github(url), None, "{url}");
        }
    }
    #[test]
    fn a_head_stands_for_a_branch_or_for_none() {
        assert_eq!([branch("ref: refs/heads/fix/a\n"), branch("41e89f5ded3d6b4\n")], [Some("fix/a"), None]);
        for elsewhere in ["../../x", "//server/share", "\\\\server\\share", "C:x", "a/../../b", ".invalid", ""] {
            assert_eq!(branch(&format!("ref: refs/heads/{elsewhere}")), None, "{elsewhere}");
        }
    }

    fn line(at: i64, what: &str) -> String {
        format!("{} {} Ada L <ada@example.com> {at} +0100\t{what}\n", "0".repeat(40), "a".repeat(40))
    }
    #[test]
    fn logs_tell_of_commits_and_pushes() {
        for (what, s) in [
            ("commit (initial): first", Some(Step::Commit)),
            ("commit: fix: it\tall", Some(Step::Commit)),
            ("commit (merge): Merge branch 'x'", Some(Step::Commit)),
            ("merge x: Merge made by the 'ort' strategy.", Some(Step::Commit)),
            ("revert: Revert \"x\"", Some(Step::Commit)),
            ("commit (amend): better", None),
            ("merge x: Fast-forward", None),
            ("rebase (pick): one", None),
            ("checkout: moving from commit to main", None),
            ("update by push", Some(Step::Push)),
            ("fetch origin: fast-forward", None),
        ] {
            assert_eq!(step(line(1, what).trim_end()), s, "{what}");
        }
        assert_eq!([step(""), step("commit: x")], [None; 2]);
    }
    #[test]
    fn only_what_happened_since_then_is_new() {
        let (one, two, three) = (line(100, "commit: one"), line(200, "commit: two"), line(300, "commit (amend): two") + &line(301, "commit: three"));
        // At first only the time tells
        let mut s = Seen::default();
        assert_eq!(s.news(&format!("{one}{two}"), 150), [Step::Commit]);
        assert_eq!(s.news(&format!("{one}{two}"), 150), []);
        assert_eq!(s.news(&format!("{one}{two}{three}"), 0), [Step::Commit]);
        // What is old may be thrown away
        assert_eq!(s.news(&line(301, "commit: three"), 0), []);
        assert_eq!(s.news(&(line(301, "commit: three") + &line(400, "commit: four")), 0), [Step::Commit]);
        // All of it is new, or none of it can be known
        assert_eq!(s.news(&line(500, "commit: elsewhere"), 0), []);
        let mut s = Seen::default();
        assert_eq!((s.news("", 0), &s), (vec![], &Seen::Missing));
        assert_eq!(s.news(&line(1, "update by push"), 1000), [Step::Push]);
    }
}
