//! The island of GitHub: the account other programs have signed in with on this computer, and what Git does in the repositories
//! here. The token is read whenever it is needed and forgotten at once. Nobody but GitHub gets to see it, and it is only used to ask.
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg, GITHUB};
use crate::state::{Subject, To, What};
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::date::{moment, Date};
use smooth_core::feeds;
use smooth_core::github::{self, Heard, News, Overview};
use smooth_core::i18n::{plural, tr};
use smooth_platform::repos::{Done, Event};
use smooth_platform::util::{self, thread};
use smooth_platform::web::{self, Answer};
use smooth_platform::{vault, Result};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MINUTE: u64 = 60_000;
/// for so long after a push somebody may open a pull request
const SOON: Duration = Duration::from_secs(10 * 60);
/// how many seconds a pull request may be old to be worth telling
const FRESH: i64 = 30 * 60;
/// after so many seconds without a key or the pointer nobody has to be told anything
const AWAY: u32 = 5 * 60;

/// what is remembered between two looks
#[derive(Default)]
pub struct Hub {
    /// the island tells what happens
    on: bool,
    /// somebody is looking at its panel
    seen: bool,
    pulls: Heard,
    news: Heard,
    /// when the notifications have changed last, in the words of GitHub
    changed: Option<String>,
    /// not to be asked for them before that
    again: Option<Instant>,
    pushed: Option<Instant>,
    /// when the account was asked for last, and the whole list of notifications
    looked: Option<Instant>,
    listed: Option<Instant>,
}

/// whose days could be had
pub enum Found {
    Account(Overview),
    /// of somebody whose user name was typed, with the full name
    Public(Vec<(Date, u8, u32)>, Option<String>),
    Nobody,
    /// nobody could be asked
    Silence,
}

/// Ask with what others have signed in with, until GitHub knows it. `None` if nobody has
fn signed_in(ask: impl Fn(&str) -> Result<Answer>) -> Option<Result<Answer>> {
    /// what GitHub does not take any more, as sums
    static REFUSED: Mutex<Vec<[u8; 32]>> = Mutex::new(vec![]);
    let kept = github::KEPT.iter().flat_map(|k| vault::kept(k)).collect();
    for t in github::tokens(kept) {
        let sum = util::digest(t.as_bytes())?;
        if REFUSED.lock().unwrap().contains(&sum) {
            continue;
        }
        match ask(&t) {
            Ok(a) if a.code == 401 => REFUSED.lock().unwrap().push(sum),
            a => return Some(a),
        }
    }
    None
}
fn look(link: &Link, user: String, account: bool) {
    let (link, turn) = (link.clone(), GITHUB.next());
    thread("github", move || {
        let (url, question) = Overview::question();
        let answer = if account { signed_in(|t| web::converse(&url, Some(t), Some(("application/json", &question)), None)) } else { None };
        if let Some(o) = answer.as_ref().and_then(|a| a.as_ref().ok()).and_then(|a| Overview::read(&a.text)) {
            return link.send(Msg::Github(turn, Found::Account(o)));
        }
        let found = match answer {
            // Somebody has signed in, and can be asked about when GitHub is well again
            Some(Err(_) | Ok(Answer { code: 500.., .. })) => Found::Silence,
            _ if !user.is_empty() && user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {
                let name = || github::full_name(&web::get(&github::person(&user)).ok()?);
                match web::get(&format!("https://github.com/users/{user}/contributions")) {
                    Ok(t) => Found::Public(feeds::contributions(&t), name()),
                    Err(e) if web::missing(&e) => Found::Public(vec![], name()),
                    Err(_) => Found::Silence,
                }
            }
            None => Found::Nobody,
            Some(_) => Found::Silence,
        };
        link.send(Msg::Github(turn, found));
    });
}
fn news(link: &Link, since: Option<String>) {
    let link = link.clone();
    thread("github", move || {
        let answer = signed_in(|t| web::converse(&News::place(), Some(t), None, since.as_deref()));
        link.send(Msg::News(answer.map(|a| a.unwrap_or_default())));
    });
}

impl App {
    /// Start or stop looking out for something to tell or to show
    pub fn demand_github(&mut self) {
        let on = self.visible && !self.game && self.st.cfg.alerts.github && self.has_github();
        if on != self.hub.on {
            self.hub.on = on;
            let _ = self.to.repos.send(on);
            self.cancel(Tick::News);
            if on {
                self.at(Tick::News, self.hub.again.unwrap_or_else(Instant::now));
                self.after(Tick::Github, 5000);
            }
        }
        let seen = self.visible && self.panel() == Some(&What::Widget(Island::Github));
        if seen != self.hub.seen {
            self.hub.seen = seen;
            if seen {
                // What is there is new enough for a minute. Also somebody may have signed in since
                let minute = Duration::from_millis(MINUTE);
                let old = |t: Option<Instant>| t.map_or_else(Instant::now, |t| t + minute);
                self.at(Tick::Github, old(self.hub.looked));
                // Unless GitHub wants to be left alone for longer
                let again = self.hub.again.filter(|t| *t > Instant::now() + minute);
                self.at(Tick::News, again.unwrap_or_else(|| old(self.hub.listed)));
            }
        }
    }
    fn has_github(&self) -> bool {
        self.st.cfg.bar.zone(Island::Github).is_some()
    }
    /// somebody has chosen another account, or whether there is one
    pub fn another_github(&mut self) {
        self.hub = Hub { on: self.hub.on, seen: self.hub.seen, ..Hub::default() };
        self.st.github.clear();
        (self.st.github_account, self.st.github_name, self.st.github_pulls, self.st.github_news) = Default::default();
        self.later(Tick::Github, 0);
        if self.hub.on {
            self.later(Tick::News, 0);
        }
    }
    pub fn look_at_github(&mut self) {
        let f = &self.st.cfg.feeds;
        // Nobody signs in for an island that is not there
        let account = f.github_account && self.has_github();
        if account || !f.github.is_empty() {
            look(&self.link, f.github.clone(), account);
            self.hub.looked = Some(Instant::now());
            self.after(Tick::Github, 60 * MINUTE);
            if account && self.st.github_news.is_none() {
                // So that the panel has them from the start, also if the island tells nothing
                self.at(Tick::News, self.hub.again.unwrap_or_else(Instant::now));
            }
        }
    }
    pub fn look_at_news(&mut self) {
        if !self.st.cfg.feeds.github_account || !self.has_github() {
            return;
        }
        if self.hub.seen || util::idle_seconds() < AWAY {
            // GitHub says when something new has come, but not when something was read. Only the whole list shows that
            let since = self.hub.changed.clone().filter(|_| !self.hub.seen);
            if since.is_none() {
                self.hub.listed = Some(Instant::now());
            }
            news(&self.link, since);
        }
        if self.hub.on || self.hub.seen {
            self.after(Tick::News, MINUTE);
        }
    }

    pub fn found_github(&mut self, found: Found) {
        let often = self.hub.on || self.hub.seen;
        let (mut account, mut pulls) = (None, None);
        let (days, name) = match found {
            Found::Account(o) => {
                if self.st.github_account.as_ref().is_some_and(|n| *n != o.login) {
                    // What was heard of before is about somebody else
                    self.hub = Hub { on: self.hub.on, seen: self.hub.seen, looked: self.hub.looked, ..Hub::default() };
                    self.st.github_news = None;
                    self.later(Tick::News, 0);
                }
                for p in self.hub.pulls.fresh(o.pulls.iter().collect(), |p| &p.made) {
                    if moment(&p.made).is_some_and(|t| util::now() - t < FRESH) {
                        self.github_tells(Subject::Pull, tr("Pull request opened"), &format!("{} #{}: {}", short(&p.repo), p.number, p.title), To::Link(p.page()));
                    }
                }
                if often {
                    let soon = self.hub.pushed.is_some_and(|t| t.elapsed() < SOON);
                    self.after(Tick::Github, if soon { MINUTE } else { 5 * MINUTE });
                }
                (account, pulls) = (Some(o.login), Some(o.pulls));
                (o.days, o.name)
            }
            // Those without an account may not ask often. A name that was told once stays
            Found::Public(days, name) => (days, name.or(self.st.github_name.take().filter(|_| self.st.github_account.is_none()))),
            Found::Nobody => Default::default(),
            Found::Silence => return self.later(Tick::Github, if often { 5 } else { 60 } * MINUTE),
        };
        if account.is_none() {
            self.st.github_news = None;
        }
        (self.st.github, self.st.github_name, self.st.github_account, self.st.github_pulls) = (days, name, account, pulls);
        self.dirty |= topic::GITHUB;
    }
    pub fn found_news(&mut self, answer: Option<Answer>) {
        let wait = match &answer {
            Some(a) if !matches!(a.code, 401 | 403 | 404) => a.rest.unwrap_or(0).max(60),
            // Nobody has signed in, or not for this
            _ => 60 * 60,
        };
        self.hub.again = answer.is_some().then(|| Instant::now() + Duration::from_secs(wait));
        if self.hub.on || self.hub.seen {
            self.later(Tick::News, wait * 1000);
        }
        let Some((a, all)) = answer.filter(|a| a.code == 200).and_then(|a| News::read(&a.text).map(|n| (a, n))) else { return };
        self.hub.changed = a.changed;
        self.st.github_news = Some(all.clone());
        self.dirty |= topic::GITHUB;
        match &self.hub.news.fresh(all, |n| &n.at)[..] {
            [] => {}
            [n] => {
                let text = [short(&n.repo), n.why()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
                self.github_tells(Subject::News, &n.title, &text, To::Link(n.page.clone()));
            }
            some => {
                let mut repos: Vec<_> = some.iter().map(|n| short(&n.repo)).collect();
                repos.dedup();
                self.github_tells(Subject::News, &plural(some.len() as u64, "new notification", "new notifications"), &repos.join(", "), To::Link(News::all()));
            }
        }
    }
    /// what Git has done here
    pub fn git_did(&mut self, all: Vec<Event>) {
        for e in all {
            let at = if e.branch.is_empty() { short(&e.repo).to_string() } else { format!("{}/{}", short(&e.repo), e.branch) };
            match e.done {
                Done::Commits(n) => {
                    let title = tr("Staged {}!").replace("{}", &plural(n, "commit", "commits"));
                    self.github_tells(Subject::Commit, &title, &at, To::Panel(What::Widget(Island::Github)));
                }
                Done::Push => {
                    self.github_tells(Subject::Push, tr("Local changes have been pushed to remote"), &at, To::Link(github::branch_page(&e.repo, &e.branch)));
                    self.hub.pushed = Some(Instant::now());
                    // GitHub needs a moment to count them
                    self.later(Tick::Github, 5000);
                }
            }
        }
    }
    fn github_tells(&mut self, about: Subject, title: &str, text: &str, to: To) {
        if self.hub.on {
            self.tell(Island::Github, about, title, text, to);
        }
    }
}
/// a repository without its owner
fn short(repo: &str) -> &str {
    repo.split_once('/').map_or(repo, |r| r.1)
}
