//! What GitHub tells about the account that other programs have signed in with on this computer. Nothing is changed there but the
//! notifications somebody is done with.
use crate::date::{moment, Date, DAY};
use crate::i18n::{plural, tr};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// the only place that ever gets to see the token
const API: &str = "https://api.github.com/";
const PAGE: &str = "https://github.com/";

/// How the names begin under which GitHub Desktop, Git and the GitHub CLI keep what they have signed in with. The one that
/// may see the most comes first
pub const KEPT: [&str; 3] = ["GitHub - https://api.github.com/", "git:https://github.com", "gh:github.com:"];

/// the tokens in what was kept under names that begin like that
pub fn tokens(kept: Vec<(String, Vec<u8>)>) -> Vec<String> {
    let ours = |name: &str| KEPT.iter().any(|k| name.strip_prefix(k).is_some_and(|rest| !k.ends_with("com") || matches!(rest, "" | "/")));
    let mut all: Vec<String> = vec![];
    for t in kept.into_iter().filter(|k| ours(&k.0)).filter_map(|k| token(&k.1)) {
        if !all.contains(&t) {
            all.push(t);
        }
    }
    all
}
/// Some write it in UTF-16. An old password is none
fn token(secret: &[u8]) -> Option<String> {
    let plain: Vec<u8> = if secret.contains(&0) { secret.iter().copied().step_by(2).collect() } else { secret.to_vec() };
    let t = String::from_utf8(plain).ok()?;
    let form = ["gho_", "ghp_", "ghu_", "github_pat_"].iter().any(|p| t.starts_with(p)) || t.len() == 40 && t.bytes().all(|b| b.is_ascii_hexdigit());
    (form && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))).then_some(t)
}

/// how far a pull request has got
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Draft,
    Open,
    Merged,
    Closed,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Pull {
    /// owner/name
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub made: String,
    pub stage: Stage,
    /// when something has happened to it last, or when it was closed
    pub at: String,
}
impl Pull {
    pub fn page(&self) -> String {
        format!("{PAGE}{}/pull/{}", self.repo, self.number)
    }
    /// where all of them are
    pub fn all() -> String {
        format!("{PAGE}pulls")
    }
    /// an open one has its place in the list, any other only for a week
    pub fn counts(&self, now: i64) -> bool {
        matches!(self.stage, Stage::Draft | Stage::Open) || moment(&self.at).is_some_and(|t| now - t < 7 * DAY)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overview {
    pub login: String,
    /// what this person is called, if GitHub was told
    pub name: Option<String>,
    /// day, level 0–4 and number, oldest first
    pub days: Vec<(Date, u8, u32)>,
    /// what this person has opened: the open ones, of which the last to change comes first, then the others, the last closed first
    pub pulls: Vec<Pull>,
}
impl Overview {
    /// where to ask for it, and what
    pub fn question() -> (String, String) {
        // Nobody can ask for what was closed last. But then it has changed too
        let q = "{viewer{login name contributionsCollection{contributionCalendar{weeks{contributionDays{date contributionCount contributionLevel}}}}\
                 open:pullRequests(first:30,states:[OPEN],orderBy:{field:UPDATED_AT,direction:DESC}){nodes{...pull}}\
                 closed:pullRequests(first:30,states:[CLOSED,MERGED],orderBy:{field:UPDATED_AT,direction:DESC}){nodes{...pull}}}}\
                 fragment pull on PullRequest{number title state isDraft createdAt updatedAt closedAt repository{nameWithOwner}}";
        (graphql(), json!({ "query": q }).to_string())
    }
    pub fn read(text: &str) -> Option<Overview> {
        let v: Value = serde_json::from_str(text).ok()?;
        let me = v.pointer("/data/viewer")?;
        let list = |v: &Value, at: &str| v.pointer(at).and_then(Value::as_array).cloned().unwrap_or_default();
        let day = |d: &Value| {
            let level = ["NONE", "FIRST_QUARTILE", "SECOND_QUARTILE", "THIRD_QUARTILE", "FOURTH_QUARTILE"].iter().position(|l| d["contributionLevel"] == *l)?;
            Some((Date::parse(d["date"].as_str()?)?, level as u8, u32::try_from(d["contributionCount"].as_u64()?).ok()?))
        };
        let pull = |p: &Value| {
            let word = |k: &str| p[k].as_str().map(String::from);
            let repo = p.pointer("/repository/nameWithOwner").and_then(Value::as_str).filter(|r| is_repo(r))?;
            let (stage, at) = match p["state"].as_str()? {
                "OPEN" if p["isDraft"] == true => (Stage::Draft, "updatedAt"),
                "OPEN" => (Stage::Open, "updatedAt"),
                "MERGED" => (Stage::Merged, "closedAt"),
                _ => (Stage::Closed, "closedAt"),
            };
            Some(Pull { repo: repo.into(), number: p["number"].as_u64()?, title: word("title")?, made: word("createdAt")?, stage, at: word(at)? })
        };
        let pulls = |at| list(me, at).iter().filter_map(pull).collect::<Vec<_>>();
        let (mut all, mut closed) = (pulls("/open/nodes"), pulls("/closed/nodes"));
        closed.sort_by(|a, b| b.at.cmp(&a.at));
        all.append(&mut closed);
        let weeks = list(me, "/contributionsCollection/contributionCalendar/weeks");
        let mut days: Vec<_> = weeks.iter().flat_map(|w| list(w, "/contributionDays")).filter_map(|d| day(&d)).collect();
        days.sort();
        Some(Overview { login: me["login"].as_str()?.into(), name: name(&me["name"]), days, pulls: all })
    }
}

fn graphql() -> String {
    format!("{API}graphql")
}

/// What somebody has done on a day. GitHub also counts other things, such as a new repository
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kinds {
    pub commits: u32,
    pub pulls: u32,
    pub issues: u32,
    pub reviews: u32,
}
impl Kinds {
    /// Where to ask for some days of the account, and what. GitHub takes the dates as they are written, and goes by the clock of whoever
    /// did something, as in the graph
    pub fn question(days: &[Date]) -> (String, String) {
        let day = |d: &Date| {
            let day = d.key();
            format!("d{}:contributionsCollection(from:\"{day}T00:00:00Z\",to:\"{day}T23:59:59Z\"){{...kinds}}", day.replace('-', "_"))
        };
        let days: Vec<_> = days.iter().map(day).collect();
        let kinds = "totalCommitContributions totalPullRequestContributions totalIssueContributions totalPullRequestReviewContributions";
        let q = format!("{{viewer{{login {}}}}}fragment kinds on ContributionsCollection{{{kinds}}}", days.join(" "));
        (graphql(), json!({ "query": q }).to_string())
    }
    /// The days there is an answer for, if that is about the same account
    pub fn read(text: &str, login: &str) -> Vec<(Date, Kinds)> {
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let day = |(name, d): (&String, &Value)| {
            let n = |kind: &str| u32::try_from(d[format!("total{kind}Contributions")].as_u64()?).ok();
            let day = Date::parse(&name.strip_prefix('d')?.replace('_', "-"))?;
            Some((day, Kinds { commits: n("Commit")?, pulls: n("PullRequest")?, issues: n("Issue")?, reviews: n("PullRequestReview")? }))
        };
        let me = v.pointer("/data/viewer").filter(|me| me["login"] == login).and_then(Value::as_object);
        me.into_iter().flatten().filter_map(day).collect()
    }
    /// The same from the page of a day, which everybody may see. `None` if nothing on it looks like one
    pub fn on_page(html: &str) -> Option<Kinds> {
        let (mut all, mut any) = (Kinds::default(), false);
        for part in html.split("TimelineItem-body").skip(1) {
            any = true;
            // "Created 7 commits in", "Opened 3 other pull requests in", "Opened their first issue on"
            let mut words = words(part);
            let did = words.next();
            let n = match words.next().unwrap_or_default() {
                "a" | "an" | "their" => 1,
                n => n.replace(',', "").parse().unwrap_or(0),
            };
            let kind = match words.find(|w| !matches!(*w, "other" | "first")) {
                Some("commit" | "commits") => &mut all.commits,
                Some("pull") if did == Some("Reviewed") => &mut all.reviews,
                Some("pull") => &mut all.pulls,
                Some("issue" | "issues") => &mut all.issues,
                _ => continue,
            };
            *kind = kind.saturating_add(n);
        }
        any.then_some(all)
    }
    pub fn sum(&self) -> u32 {
        [self.commits, self.pulls, self.issues, self.reviews].into_iter().fold(0, u32::saturating_add)
    }
}
/// what there is to read on a page
fn words(html: &str) -> impl Iterator<Item = &str> {
    html.split('<').flat_map(|p| p.rsplit_once('>').map_or(p, |p| p.1).split_whitespace())
}
/// the page with what somebody has done on a day
pub fn day_page(user: &str, day: Date) -> String {
    format!("{PAGE}{user}?tab=overview&from={0}&to={0}", day.key())
}
/// "3 contributions on December 30th."
pub fn on_day(n: u32, day: &str) -> String {
    let text = if n == 0 { tr("No contributions on {date}.").into() } else { plural(n.into(), "contribution on {date}.", "contributions on {date}.") };
    text.replace("{date}", day)
}

/// where everybody may ask about somebody
pub fn person(user: &str) -> String {
    format!("{API}users/{user}")
}
/// what the one asked about is called, if GitHub was told
pub fn full_name(text: &str) -> Option<String> {
    name(&serde_json::from_str::<Value>(text).ok()?["name"])
}
fn name(v: &Value) -> Option<String> {
    Some(v.as_str()?.trim()).filter(|n| !n.is_empty()).map(String::from)
}

/// one step of a path, and nothing that could lead elsewhere
fn is_step(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('.') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
/// `owner/name`
pub(crate) fn is_repo(s: &str) -> bool {
    s.split_once('/').is_some_and(|(owner, name)| is_step(owner) && is_step(name))
}
/// the page of a branch
pub fn branch_page(repo: &str, branch: &str) -> String {
    format!("{PAGE}{repo}/tree/{}", branch.split('/').map(crate::search::encode).collect::<Vec<_>>().join("/"))
}

/// something GitHub wants to be noticed
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// What comes later about the same thing has the same one
    pub id: String,
    pub repo: String,
    pub title: String,
    /// what it is about, and why one hears of it, in the words of GitHub
    pub kind: String,
    reason: String,
    pub at: String,
    pub page: String,
}
impl News {
    /// where to ask for them
    pub fn place() -> String {
        format!("{API}notifications")
    }
    /// where all of them are
    pub fn all() -> String {
        format!("{PAGE}notifications")
    }
    pub fn read(text: &str) -> Option<Vec<News>> {
        let v: Vec<Value> = serde_json::from_str(text).ok()?;
        let one = |t: &Value| {
            let (s, word) = (&t["subject"], |v: &Value| v.as_str().unwrap_or_default().to_string());
            let repo = t.pointer("/repository/full_name").and_then(Value::as_str).filter(|r| is_repo(r))?;
            let id = t["id"].as_str().filter(|id| is_step(id))?;
            let kind = word(&s["type"]);
            let page = page(repo, &kind, &word(&s["url"]), &word(&s["latest_comment_url"]));
            Some(News { id: id.into(), repo: repo.into(), title: word(&s["title"]), kind, reason: word(&t["reason"]), at: word(&t["updated_at"]), page })
        };
        Some(v.iter().filter(|t| t["unread"] != false).filter_map(one).collect())
    }
    /// why one hears of it, or else what it is about
    pub fn why(&self) -> &'static str {
        match (self.reason.as_str(), self.kind.as_str()) {
            ("review_requested" | "approval_requested", _) => tr("Your review is wanted"),
            ("mention" | "team_mention", _) => tr("You were mentioned"),
            ("assign", _) => tr("Assigned to you"),
            ("security_alert", _) => tr("Security alert"),
            (_, "PullRequest") => tr("Pull request"),
            (_, "Issue") => tr("Issue"),
            (_, "Release") => tr("Release"),
            (_, "Discussion") => tr("Discussion"),
            _ => "",
        }
    }
    /// What GitHub has to be told once it is done, one after the other: where, and what to put there. Without that, what is there goes.
    /// `silent`: nothing more is to come about it
    pub fn done(&self, silent: bool) -> Vec<(String, Option<String>)> {
        let thread = format!("{}/threads/{}", News::place(), self.id);
        // To be without a subscription is not enough for those who watch the whole repository
        let mute = silent.then(|| (format!("{thread}/subscription"), Some(json!({ "ignored": true }).to_string())));
        mute.into_iter().chain([(thread, None)]).collect()
    }
}
/// what can be done with a notification
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Open,
    /// it leaves the list
    Done,
    /// The same, and nothing more comes about it until somebody mentions this person
    Unsubscribe,
    /// Keep it on this computer, or let go of it
    Keep,
}

/// The notifications somebody keeps, by account. GitHub has a list for that too, but programs cannot put anything there
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept(BTreeMap<String, Vec<News>>);
impl Kept {
    pub fn of(&self, login: &str) -> &[News] {
        self.0.get(login).map_or(&[], |all| all)
    }
    /// Returns whether it was kept
    pub fn release(&mut self, login: &str, id: &str) -> bool {
        let Some(all) = self.0.get_mut(login) else { return false };
        let before = all.len();
        all.retain(|n| n.id != id);
        all.len() < before
    }
    /// Keep it, or let go of it if it is kept
    pub fn turn(&mut self, login: &str, n: &News) {
        if !self.release(login, &n.id) {
            self.0.entry(login.into()).or_default().push(n.clone());
        }
    }
    /// What GitHub tells about one of them now takes its place. Returns whether anything is different
    pub fn renew(&mut self, login: &str, told: &[News]) -> bool {
        let mut any = false;
        for old in self.0.get_mut(login).into_iter().flatten() {
            if let Some(new) = told.iter().find(|n| n.id == old.id && *n != old) {
                (*old, any) = (new.clone(), true);
            }
        }
        any
    }
}
/// Everything that belongs in the list, the newest first, and whether it is kept: what GitHub tells, and what is kept though somebody has read it.
/// `gone`: what is done, by its id and the time it had then. What comes later about that is there again
pub fn listed<'a>(told: &'a [News], kept: &'a [News], gone: &HashMap<String, String>) -> Vec<(&'a News, bool)> {
    let among = |all: &[News], n: &News| all.iter().any(|k| k.id == n.id);
    let read = kept.iter().filter(|n| !among(told, n));
    let all = told.iter().chain(read).filter(|n| gone.get(&n.id).is_none_or(|at| n.at > *at));
    let mut all: Vec<_> = all.map(|n| (n, among(kept, n))).collect();
    all.sort_by(|a, b| b.0.at.cmp(&a.0.at));
    all
}
/// The page for people about something only the address for programs is told of
fn page(repo: &str, kind: &str, url: &str, comment: &str) -> String {
    let last = |u: &str, before: &str| u.strip_prefix(API)?.rsplit_once(before).map(|x| x.1).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric())).map(String::from);
    let rest = match kind {
        "PullRequest" => last(url, "/pulls/").map(|n| format!("pull/{n}")),
        "Issue" => last(url, "/issues/").map(|n| format!("issues/{n}")),
        "Commit" => last(url, "/commits/").map(|n| format!("commit/{n}")),
        "Release" => Some("releases".into()),
        "Discussion" => Some("discussions".into()),
        "CheckSuite" | "WorkflowRun" => Some("actions".into()),
        "RepositoryInvitation" => Some("invitations".into()),
        _ => None,
    };
    let newest = last(comment, "/issues/comments/").filter(|_| matches!(kind, "PullRequest" | "Issue")).map(|n| format!("#issuecomment-{n}"));
    match rest {
        Some(r) => format!("{PAGE}{repo}/{r}{}", newest.unwrap_or_default()),
        None => format!("{PAGE}{repo}"),
    }
}

/// up to when everything was heard of. The times of GitHub are all written alike, so the later one is the greater one
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard(Option<String>);
impl Heard {
    /// what has come since the last time, the oldest first. The first time nobody can say what is new
    pub fn fresh<T>(&mut self, mut all: Vec<T>, at: impl Fn(&T) -> &str) -> Vec<T> {
        all.sort_by(|a, b| at(a).cmp(at(b)));
        let before = self.0.clone();
        let last = all.last().map_or("", |t| at(t));
        if before.as_deref().is_none_or(|b| last > b) {
            self.0 = Some(last.into());
        }
        all.retain(|t| before.as_deref().is_some_and(|b| at(t) > b));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::slice::from_ref;

    #[test]
    fn a_token_is_read_however_it_was_kept() {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let kept = |name: &str, secret: Vec<u8>| (name.to_string(), secret);
        let (desktop, git) = ("GitHub - https://api.github.com/ada", "git:https://github.com");
        assert_eq!(tokens(vec![kept(desktop, b"gho_a1".to_vec()), kept(git, wide("gho_b2")), kept("gh:github.com:", b"gho_b2".to_vec())]), ["gho_a1", "gho_b2"]);
        assert_eq!(tokens(vec![kept("git:https://github.com/", wide(&"0f".repeat(20)))]), ["0f".repeat(20)]);
        for (name, secret) in [
            ("git:https://github.company.com", b"gho_a1".to_vec()),
            ("git:https://gitlab.com", b"gho_a1".to_vec()),
            (git, wide("my old password")),
            (git, b"gho_a\r\nCookie: x".to_vec()),
            (git, vec![0xff, 0xfe, 0x00]),
            (git, vec![]),
        ] {
            assert!(tokens(vec![kept(name, secret)]).is_empty(), "{name}");
        }
    }

    #[test]
    fn an_account_tells_its_days_and_pull_requests() {
        let (at, q) = Overview::question();
        assert!(at == "https://api.github.com/graphql" && serde_json::from_str::<Value>(&q).unwrap()["query"].as_str().unwrap().matches('{').count() == q.matches('}').count() - 1);
        let pull = |n: u64, state: &str, draft: bool, changed: &str, closed: Value| {
            json!({"number": n, "title": "Faster engine", "state": state, "isDraft": draft, "createdAt": "2026-12-20T10:00:00Z", "updatedAt": changed, "closedAt": closed,
                "repository": {"nameWithOwner": if n == 8 { "../../evil" } else { "ada/engine" }}})
        };
        let day = |date: &str, n: u32, level: &str| json!({"date": date, "contributionCount": n, "contributionLevel": level});
        let all = json!({"data": {"viewer": {
            "login": "ada", "name": " Ada Nowak ",
            "contributionsCollection": {"contributionCalendar": {"weeks": [{"contributionDays": [day("2026-12-29", 13, "THIRD_QUARTILE"), day("2026-12-28", 0, "NONE")]}]}},
            "open": {"nodes": [null, pull(7, "OPEN", false, "2026-12-29T10:00:00Z", Value::Null), pull(8, "OPEN", false, "x", Value::Null), pull(5, "OPEN", true, "2026-12-28T10:00:00Z", Value::Null)]},
            // Somebody has still written something to the one that was closed first
            "closed": {"nodes": [pull(3, "CLOSED", false, "2026-12-29T12:00:00Z", json!("2026-12-21T10:00:00Z")), pull(4, "MERGED", false, "2026-12-27T10:00:00Z", json!("2026-12-27T10:00:00Z"))]},
        }}});
        let o = Overview::read(&all.to_string()).unwrap();
        assert_eq!((o.login.as_str(), o.name.as_deref(), &o.days[..]), ("ada", Some("Ada Nowak"), &[(Date::new(2026, 12, 28), 0, 0), (Date::new(2026, 12, 29), 3, 13)][..]));
        assert_eq!(
            o.pulls.iter().map(|p| (p.number, p.stage, p.at.as_str())).collect::<Vec<_>>(),
            [(7, Stage::Open, "2026-12-29T10:00:00Z"), (5, Stage::Draft, "2026-12-28T10:00:00Z"), (4, Stage::Merged, "2026-12-27T10:00:00Z"), (3, Stage::Closed, "2026-12-21T10:00:00Z")]
        );
        assert_eq!(o.pulls[0].page(), "https://github.com/ada/engine/pull/7");
        assert_eq!(Overview::read(r#"{"data":null,"errors":[{"message":"no"}]}"#), None);
    }

    #[test]
    fn an_account_tells_what_was_done_on_a_day() {
        let days = [Date::new(2026, 12, 30), Date::new(2026, 1, 2)];
        let (at, q) = Kinds::question(&days);
        let q = serde_json::from_str::<Value>(&q).unwrap()["query"].as_str().unwrap().to_string();
        assert!(at == "https://api.github.com/graphql" && q.matches('{').count() == q.matches('}').count());
        assert!(q.contains(r#"d2026_12_30:contributionsCollection(from:"2026-12-30T00:00:00Z",to:"2026-12-30T23:59:59Z"){...kinds} d2026_01_02:"#), "{q}");
        let names = ["totalCommitContributions", "totalPullRequestContributions", "totalIssueContributions", "totalPullRequestReviewContributions"];
        assert!(names.iter().all(|n| q.contains(n)));
        let day = |all: [u32; 4]| names.into_iter().zip(all).collect::<Value>();
        let all = json!({"data": {"viewer": {"login": "ada", "d2026_12_30": day([2, 1, 0, 4]), "d2026_01_02": null, "d2026_13_45": day([1, 0, 0, 0])}}}).to_string();
        let found = Kinds::read(&all, "ada");
        assert_eq!(found, [(days[0], Kinds { commits: 2, pulls: 1, issues: 0, reviews: 4 })], "GitHub has said nothing about the other one");
        assert_eq!(found[0].1.sum(), 7);
        assert!(Kinds::read(&all, "grace").is_empty(), "somebody else has signed in since");
        assert!(Kinds::read(r#"{"data":null,"errors":[{"message":"Resource limits for this query exceeded."}]}"#, "ada").is_empty());
    }

    #[test]
    fn the_page_of_a_day_tells_what_was_done_on_it() {
        let page = |all: &[&str]| all.iter().map(|t| format!("<div class=\"TimelineItem-body\">\n <summary><span class=\"f4\" title=\"a > b\">{t}</span>\n")).collect::<String>();
        let kinds = |all: &[&str]| Kinds::on_page(&page(all)).map(|k| [k.commits, k.pulls, k.issues, k.reviews]);
        assert_eq!(kinds(&["Created 1,234\n commits in <a>2 repositories</a>", "Created 1 repository"]), Some([1234, 0, 0, 0]));
        assert_eq!(
            kinds(&["Created a pull request in <a>ada/engine</a> that received 2 comments", "Opened 3 other pull requests in 2 repositories", "Opened their first pull request on GitHub in"]),
            Some([0, 5, 0, 0])
        );
        assert_eq!(kinds(&["Created an issue in ada/engine", "Opened 6 issues in 4 repositories", "Opened 1 other issue in", "Reviewed 11 pull requests in"]), Some([0, 0, 8, 11]));
        assert_eq!(kinds(&["Joined GitHub", "32 contributions in private repositories", "Started 1 discussion in", ""]), Some([0; 4]), "none of these is one of the kinds");
        assert_eq!(kinds(&[]), None);
        assert_eq!(day_page("ada", Date::new(2026, 12, 30)), "https://github.com/ada?tab=overview&from=2026-12-30&to=2026-12-30");
    }

    #[test]
    fn what_was_closed_leaves_the_list_after_a_week() {
        let now = moment("2027-01-01T12:00:00Z").unwrap();
        let counts = |stage, at: &str| Pull { repo: "ada/engine".into(), number: 7, title: String::new(), made: at.into(), stage, at: at.into() }.counts(now);
        for stage in [Stage::Merged, Stage::Closed] {
            let all = ["2027-01-01T11:59:00Z", "2026-12-25T12:00:01Z", "2026-12-25T12:00:00Z", "2026-12-01T12:00:00Z", "", "soon"];
            assert_eq!(all.map(|at| counts(stage, at)), [true, true, false, false, false, false], "{stage:?}");
        }
        assert!([Stage::Open, Stage::Draft].into_iter().all(|s| counts(s, "2020-01-01T12:00:00Z")), "nobody has closed them");
    }

    #[test]
    fn somebody_has_a_name_or_only_a_user_name() {
        assert_eq!(person("octocat"), "https://api.github.com/users/octocat");
        assert_eq!(full_name(r#"{"login":"octocat","name":"The Octocat"}"#).as_deref(), Some("The Octocat"));
        for none in [r#"{"login":"ada","name":null}"#, r#"{"login":"ada","name":"  "}"#, r#"{"message":"Not Found"}"#, "[]", "<html>", ""] {
            assert_eq!(full_name(none), None, "{none}");
        }
    }

    #[test]
    fn a_notification_leads_to_its_page() {
        let all = |kind: &str, url: &str, comment: &str, reason: &str| {
            let t = json!([{"id": "1", "unread": true, "reason": reason, "updated_at": "2026-12-30T09:00:00Z", "repository": {"full_name": "ada/engine"},
                "subject": {"title": "Notes", "url": url, "latest_comment_url": comment, "type": kind}}]);
            News::read(&t.to_string()).unwrap().remove(0)
        };
        let api = |s: &str| format!("https://api.github.com/repos/ada/engine/{s}");
        for (kind, url, comment, to) in [
            ("PullRequest", api("pulls/5"), api("pulls/5"), "/pull/5"),
            ("Issue", api("issues/6"), api("issues/comments/99"), "/issues/6#issuecomment-99"),
            ("Commit", api("commits/0af1"), String::new(), "/commit/0af1"),
            ("CheckSuite", String::new(), String::new(), "/actions"),
            ("Issue", "https://example.com/repos/ada/engine/issues/6".into(), String::new(), ""),
            ("Something new", api("things/1"), String::new(), ""),
        ] {
            assert_eq!(all(kind, &url, &comment, "").page, format!("https://github.com/ada/engine{to}"), "{kind}");
        }
        assert_eq!(
            ["review_requested", "mention", "subscribed", "ci_activity"].map(|r| all("PullRequest", "", "", r).why()),
            ["Your review is wanted", "You were mentioned", "Pull request", "Pull request"]
        );
        assert_eq!(all("CheckSuite", "", "", "ci_activity").why(), "");
        let none = r#"[{"id":"1","unread":false,"repository":{"full_name":"a/b"}},{"id":"1","repository":{"full_name":"a"}},{"id":"../1","repository":{"full_name":"a/b"}},{"repository":{"full_name":"a/b"}}]"#;
        assert_eq!(News::read(none), Some(vec![]));
        assert_eq!(News::read(r#"{"message":"Bad credentials"}"#), None);
        assert_eq!(branch_page("ada/engine", "fix/ä b"), "https://github.com/ada/engine/tree/fix/%C3%A4%20b");
    }

    fn told(id: &str, hour: u32) -> News {
        let t = json!([{"id": id, "reason": "subscribed", "updated_at": format!("2027-01-02T{hour:02}:00:00Z"), "repository": {"full_name": "ada/engine"}, "subject": {"title": format!("No. {id}"), "type": "Issue"}}]);
        News::read(&t.to_string()).unwrap().remove(0)
    }

    #[test]
    fn github_hears_what_somebody_is_done_with() {
        let n = told("71", 9);
        let thread = "https://api.github.com/notifications/threads/71";
        assert_eq!(n.done(false), [(thread.into(), None)]);
        assert_eq!(n.done(true), [(format!("{thread}/subscription"), Some(r#"{"ignored":true}"#.into())), (thread.into(), None)], "only then it may leave the list");
    }

    #[test]
    fn what_is_kept_stays_after_it_was_read() {
        let mut kept = Kept::default();
        let (a, b, c) = (told("1", 9), told("2", 8), told("3", 7));
        let list = |told: &[News], kept: &Kept, gone: &[(&str, &News)]| {
            let gone = gone.iter().map(|(id, n)| (id.to_string(), n.at.clone())).collect();
            listed(told, kept.of("ada"), &gone).into_iter().map(|(n, kept)| format!("{}{}", n.id, if kept { "*" } else { "" })).collect::<Vec<_>>().join(" ")
        };
        let all = [a.clone(), b.clone(), c.clone()];
        assert_eq!(list(&all, &kept, &[]), "1 2 3");
        kept.turn("ada", &b);
        assert_eq!((list(&all, &kept, &[]), list(&[a.clone(), c.clone()], &kept, &[]), list(&[], &kept, &[])), ("1 2* 3".into(), "1 2* 3".into(), "2*".into()));
        assert_eq!((kept.of("grace").len(), kept.release("grace", "2"), kept.release("ada", "3")), (0, false, false), "somebody else has not kept it");
        // Somebody has answered in the meantime
        let later = told("2", 11);
        assert!(kept.renew("ada", &[a.clone(), later.clone()]) && !kept.renew("ada", &[a.clone(), later.clone()]) && !kept.renew("grace", from_ref(&b)));
        assert_eq!((list(&all, &kept, &[]), list(&[], &kept, &[])), ("1 2* 3".into(), "2*".into()));
        assert_eq!(kept.of("ada"), [later]);
        // It is the same after the next start
        let text = serde_json::to_string(&kept).unwrap();
        assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), kept);
        kept.turn("ada", &a);
        assert!(kept.release("ada", "2") && !kept.release("ada", "2"));
        assert_eq!(list(&[], &kept, &[]), "1*");
        kept.turn("ada", &a);
        assert_eq!(list(&[], &kept, &[]), "");
    }

    #[test]
    fn what_is_done_comes_back_only_with_something_new() {
        let (a, b) = (told("1", 9), told("2", 8));
        let gone = HashMap::from([("2".to_string(), b.at.clone())]);
        let ids = |told: &[News], kept: &[News]| listed(told, kept, &gone).into_iter().map(|n| n.0.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&[a.clone(), b.clone()], &[]), ["1"], "GitHub may take a while to notice");
        assert!(ids(&[], from_ref(&b)).is_empty(), "kept or not");
        assert_eq!(ids(&[told("2", 10), a], &[b]), ["2", "1"]);
    }

    #[test]
    fn only_what_came_later_is_new() {
        let mut heard = Heard::default();
        let mut new = |v: &[&'static str]| heard.fresh(v.to_vec(), |s| s);
        assert!(new(&["2026-12-30T09:00:00Z", "2026-12-29T09:00:00Z"]).is_empty(), "all of it was there before");
        assert!(new(&["2026-12-30T09:00:00Z"]).is_empty());
        assert_eq!(new(&["2026-12-30T09:05:00Z", "2026-12-30T09:01:00Z", "2026-12-30T09:00:00Z"]), ["2026-12-30T09:01:00Z", "2026-12-30T09:05:00Z"]);
        assert!(new(&[]).is_empty() && new(&["2026-12-30T09:05:00Z"]).is_empty(), "what is read and comes back is not new");
        let mut nothing = Heard::default();
        assert!(nothing.fresh(Vec::<&str>::new(), |s| s).is_empty());
        assert_eq!(nothing.fresh(vec!["2026-12-30T09:05:00Z"], |s| s).len(), 1);
    }
}
