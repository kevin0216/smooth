//! The panel of GitHub: whose page it is, and for somebody who has signed in, what is going on there.
use super::bar::utc;
use super::home::ago;
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::date::moment;
use smooth_core::github::{News, Pull, Stage};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const WIDE: f32 = 400.0;
/// how high the panel is without lists, and what is around the lists if there are any
const ALONE: f32 = 260.0;
const AROUND: f32 = 246.0;
/// how much higher the head is with a full name
const NAMED: f32 = 12.0;
const HEADING: f32 = 34.0;
const ROW: f32 = 44.0;
/// the line that nothing is in a list
const NOTHING: f32 = 24.0;
/// so much of the lists can be seen at once
const MOST: f32 = 400.0;
/// how far the light under the pointer goes beyond what is in a row
const EDGE: f32 = 8.0;

/// a list, what it says while it is empty, and where there is more of it
struct List<'a> {
    name: &'static str,
    none: &'static str,
    more: String,
    rows: Vec<Row<'a>>,
}
struct Row<'a> {
    /// none of the glyphs looks like an issue
    glyph: Option<char>,
    col: Color,
    title: &'a str,
    /// owner/name
    repo: &'a str,
    number: Option<u64>,
    /// how it is, or why it is there
    word: &'static str,
    at: &'a str,
    to: String,
}
/// what GitHub paints merged ones with
fn merged(c: &Palette) -> Color {
    match c.dark {
        _ if c.edge.is_some() => c.accent,
        true => rgb(0xab7df8),
        false => rgb(0x8250df),
    }
}
fn pull<'a>(p: &'a Pull, c: &Palette) -> Row<'a> {
    let (word, col) = match p.stage {
        Stage::Draft => (tr("Draft"), c.faint),
        Stage::Open => ("", c.good),
        Stage::Merged => (tr("Merged"), merged(c)),
        Stage::Closed => (tr("Closed"), c.bad),
    };
    Row { glyph: Some(g::MERGE), col, title: &p.title, repo: &p.repo, number: Some(p.number), word, at: &p.at, to: p.page() }
}
fn news<'a>(n: &'a News, c: &Palette) -> Row<'a> {
    let glyph = Some(match n.kind.as_str() {
        "PullRequest" => g::MERGE,
        "Release" => g::TAG,
        "Discussion" => g::CHAT,
        "Commit" => g::CODE,
        "RepositoryVulnerabilityAlert" | "RepositoryDependabotAlertsThread" => g::SHIELD,
        _ => g::BELL,
    });
    let glyph = glyph.filter(|_| n.kind != "Issue");
    Row { glyph, col: c.accent, title: &n.title, repo: &n.repo, number: None, word: n.why(), at: &n.at, to: n.page.clone() }
}
/// Those of somebody who has signed in. What GitHub has not said anything about is no empty list
fn lists(st: &State) -> Vec<List<'_>> {
    let (now, c) = (utc(st), &st.pal);
    let pulls = st.github_pulls.iter().map(|all| List {
        name: tr("Pull requests"),
        none: tr("No open pull requests"),
        more: Pull::all(),
        rows: all.iter().filter(|p| p.counts(now)).map(|p| pull(p, c)).collect(),
    });
    let told = st.github_news.iter().filter(|_| st.github_account.is_some());
    let told = told.map(|all| List { name: tr("Notifications"), none: tr("No notifications"), more: News::all(), rows: all.iter().map(|n| news(n, c)).collect() });
    pulls.chain(told).collect()
}
fn height(all: &[List]) -> f32 {
    all.iter().map(|l| HEADING + if l.rows.is_empty() { NOTHING } else { l.rows.len() as f32 * ROW }).sum()
}
/// the full name, if that says more than the user name
fn name<'a>(st: &'a State, user: &str) -> Option<&'a str> {
    st.github_name.as_deref().filter(|n| !n.eq_ignore_ascii_case(user))
}
/// who has signed in, or whose user name was typed
pub fn user(st: &State) -> &str {
    st.github_account.as_ref().unwrap_or(&st.cfg.feeds.github)
}

/// `max`: as high as that at most
pub fn size(st: &State, max: f32) -> (f32, f32) {
    let head = if name(st, user(st)).is_some() { NAMED } else { 0.0 };
    let below = match height(&lists(st)) {
        0.0 => ALONE,
        all => AROUND + all.min(MOST),
    };
    (WIDE, (head + below).min(max))
}

/// whose page it is: the full name, and the user name below it
pub fn head(ui: &mut Ui, a: &mut Rect, profile: Act) {
    let (st, c) = (ui.st, ui.c);
    let user = user(st);
    let name = name(st, user);
    let mut h = a.cut_top(24.0 + name.map_or(0.0, |_| NAMED));
    a.cut_top(6.0);
    let wide = ui.p.measure(user, 12.5, 400).max(name.map_or(0.0, |n| ui.p.measure(n, 13.0, 600)));
    let mut r = h.cut_right((wide + 4.0).min(h.w - 80.0));
    if !user.is_empty() {
        // Also the way to see whether the user name is right, as long as there is nothing else
        ui.spot(rect(r.x - 4.0, r.y, r.w + 12.0, r.h), tr("Open profile"), 8.0, profile).detail = aloud(name.unwrap_or(user), name.map_or("", |_| user));
    }
    ui.p.verbatim(|| {
        if let Some(n) = name {
            ui.right(n, r.cut_top(19.0), 13.0, 600, c.text);
            r.h = 17.0;
        }
        ui.right(user, r, 12.5, 400, c.dim);
    });
    ui.text("GitHub", h, 15.0, 600, c.text);
}
/// what is left of the panel is for the lists
pub fn rest(ui: &mut Ui, mut a: Rect) {
    a.cut_top(4.0);
    let all = height(&lists(ui.st));
    if all > 0.0 {
        ui.out.body = Some((a.inset(-EDGE, 0.0), all));
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for l in lists(st) {
        let mut h = a.cut_top(HEADING);
        h.cut_top(8.0);
        let wide = ui.p.measure(l.name, 12.5, 600) + 3.0;
        ui.spot(rect(h.x, h.y, EDGE + wide + 22.0, h.h), l.name, 9.0, Act::Url(l.more)).detail = tr("Show all").into();
        h.cut_left(EDGE);
        ui.text(l.name, h.cut_left(wide), 12.5, 600, c.dim);
        ui.p.icon(g::RIGHT, h.cut_left(14.0), 8.0, c.dim);
        if l.rows.is_empty() {
            ui.text(l.none, a.cut_top(NOTHING).inset(EDGE, 0.0), 12.5, 400, c.faint);
        }
        for x in l.rows {
            row(ui, a.cut_top(ROW), x);
        }
    }
}
fn row(ui: &mut Ui, r: Rect, x: Row) {
    let c = ui.c;
    let when = moment(x.at).map_or(String::new(), |t| ago(ui.st, t));
    let about = |repo: &str| {
        let number = x.number.map_or(String::new(), |n| format!(" #{n}"));
        format!("{repo}{number}{}{}", if x.word.is_empty() { "" } else { " · " }, x.word)
    };
    let mut q = r.inset(EDGE, 0.0);
    let sign = q.cut_left(18.0);
    match x.glyph {
        Some(glyph) => ui.p.icon(glyph, sign, 15.0, x.col),
        None => {
            ui.p.stroke(sign.center(14.0, 14.0), 7.0, 1.3, x.col);
            ui.p.circle(sign.cx(), sign.cy(), 1.9, x.col);
        }
    }
    q.cut_left(11.0);
    let (mut top, below) = (rect(q.x, q.y + 4.0, q.w, 19.0), rect(q.x, q.y + 23.0, q.w, 17.0));
    ui.right(&when, top.cut_right(ui.p.measure(&when, 11.5, 400) + 4.0), 11.5, 400, c.faint);
    top.cut_right(8.0);
    let (full, short) = (about(x.repo), about(x.repo.rsplit('/').next().unwrap_or_default()));
    ui.p.verbatim(|| {
        ui.text(x.title, top, 13.0, 600, c.text);
        // Without the owner, if there is no room for both
        ui.text(if ui.p.measure(&full, 12.0, 400) < below.w { &full } else { &short }, below, 12.0, 400, c.dim);
    });
    let cut = ui.p.measure(x.title, 13.0, 600) > top.w;
    let s = ui.spot(r.inset(0.0, 1.0), &aloud(x.title, &full), 12.0, Act::Url(x.to));
    s.detail = when;
    s.tip = cut.then(|| x.title.into());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use crate::views::widgets;
    use smooth_core::config::Island;
    use smooth_core::date::{Date, DAY};

    const PANEL: What = What::Widget(Island::Github);

    /// so many days ago
    fn at(days: i64) -> String {
        format!("{}T00:00:00Z", Date::of(smooth_platform::util::now() - days * DAY).key())
    }
    fn pull(number: u64, stage: Stage, days: i64) -> Pull {
        Pull { repo: "ada/engine".into(), number, title: "Faster".into(), made: at(days), stage, at: at(days) }
    }
    /// somebody who has signed in, with what was opened and so many notifications
    fn ada(pulls: Vec<Pull>, news: usize) -> State {
        let mut st = state();
        st.github = vec![(st.today(), 1, 3)];
        (st.github_account, st.github_name) = (Some("ada".into()), Some("Ada Nowak".into()));
        st.github_pulls = Some(pulls);
        let one = serde_json::json!({ "subject": { "title": "Notes", "type": "Release" }, "reason": "subscribed", "updated_at": at(1), "repository": { "full_name": "ada/notes" } });
        st.github_news = News::read(&serde_json::Value::from(vec![one; news]).to_string());
        st
    }
    /// what the panel shows, and everything in its lists
    fn shown(easel: &Easel, st: &State, high: f32) -> ((f32, f32), Out, Vec<Spot>) {
        let size = widgets::size(st, screen(high), &PANEL);
        let out = easel.draw(st, screen(high), size, |ui| widgets::draw(ui, &PANEL));
        let rows = out.body.map(|(r, all)| easel.draw(st, screen(high), (r.w, all), |ui| widgets::body(ui, &PANEL)).spots);
        (size, out, rows.unwrap_or_default())
    }

    #[test]
    fn everything_in_the_lists_can_be_reached() {
        let easel = Easel::new();
        for (pulls, news, high) in [(0, 0, 1000.0), (2, 1, 1000.0), (4, 3, 1000.0), (4, 30, 1000.0), (4, 30, 500.0)] {
            let st = ada((1..=pulls).map(|n| pull(n, Stage::Open, 30)).collect(), news);
            let ((w, h), out, rows) = shown(&easel, &st, high);
            let (r, all) = out.body.unwrap();
            assert_eq!(rows.len() as u64, 2 + pulls + news as u64, "the two headings lead somewhere too");
            assert!(rows.windows(2).all(|x| x[0].r.bottom() <= x[1].r.y) && rows.iter().all(|s| s.r.x >= 0.0 && s.r.right() <= r.w && s.r.bottom() <= all));
            assert!(r.y > out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max) && r.x >= 0.0 && r.right() <= w && r.bottom() < h - 16.0, "{r:?}");
            // It scrolls only if there is more than fits, and then nobody sees a part of the panel that is empty
            let most = all.min(MOST).min(high - 90.0 - AROUND - NAMED);
            assert!((most..most + 2.0).contains(&r.h), "{pulls} and {news} on {high}: {} of {all}", r.h);
            assert!(h <= high - 90.0);
        }
    }

    #[test]
    fn each_row_leads_to_its_page() {
        let easel = Easel::new();
        let (_, out, rows) = shown(&easel, &ada(vec![pull(7, Stage::Open, 40), pull(6, Stage::Draft, 9), pull(5, Stage::Merged, 2)], 1), 1000.0);
        let to = |s: &Spot| if let Act::Url(u) = &s.act { u.trim_start_matches("https://github.com/").to_string() } else { String::new() };
        assert_eq!(rows.iter().map(to).collect::<Vec<_>>(), ["pulls", "ada/engine/pull/7", "ada/engine/pull/6", "ada/engine/pull/5", "notifications", "ada/notes/releases"]);
        assert_eq!(
            rows.iter().map(|s| (s.label.as_str(), s.detail.as_str())).collect::<Vec<_>>()[1..4],
            [("Faster. ada/engine #7", "40 days"), ("Faster. ada/engine #6 · Draft", "9 days"), ("Faster. ada/engine #5 · Merged", "2 days")]
        );
        assert_eq!((to(&out.spots[0]), out.spots[0].detail.as_str()), ("ada".into(), "Ada Nowak. ada"));
    }

    #[test]
    fn a_title_without_enough_room_is_in_a_bubble() {
        let easel = Easel::new();
        let long = "Faster ".repeat(12);
        let st = ada(vec![Pull { title: long.clone(), ..pull(7, Stage::Open, 2) }, pull(6, Stage::Open, 2)], 0);
        let tips: Vec<_> = shown(&easel, &st, 1000.0).2.into_iter().map(|s| s.tip).collect();
        assert_eq!(tips, [None, Some(long), None, None]);
    }

    #[test]
    fn what_was_closed_more_than_a_week_ago_takes_no_room() {
        let easel = Easel::new();
        let (new, old) = (pull(2, Stage::Merged, 5), [pull(1, Stage::Closed, 8), pull(3, Stage::Merged, 300)]);
        let (small, _, rows) = shown(&easel, &ada(old.to_vec(), 0), 1000.0);
        assert_eq!(rows.len(), 2, "there is none to show");
        let (large, _, rows) = shown(&easel, &ada([&[new][..], &old].concat(), 0), 1000.0);
        assert!(rows.len() == 3 && rows[1].label.contains("#2"));
        assert_eq!(large.1, small.1 + ROW - NOTHING);
    }

    #[test]
    fn a_user_name_that_was_typed_brings_a_name_but_no_lists() {
        let easel = Easel::new();
        let mut st = ada(vec![pull(1, Stage::Open, 1)], 1);
        (st.github_account, st.github_pulls) = (None, None);
        st.cfg.feeds.github = "ada".into();
        let (size, out, _) = shown(&easel, &st, 1000.0);
        assert!(size == (WIDE, ALONE + NAMED) && out.body.is_none());
        assert_eq!(out.spots[0].detail, "Ada Nowak. ada");
        // The same word twice says nothing more
        st.github_name = Some("Ada".into());
        let (size, out, _) = shown(&easel, &st, 1000.0);
        assert_eq!((size.1, out.spots[0].detail.as_str()), (ALONE, "ada"));
        st.github_name = None;
        assert_eq!(shown(&easel, &st, 1000.0).0, size);
        // However long it is, it does not cover the title
        st.github_name = Some("Ada ".repeat(60));
        let s = &shown(&easel, &st, 1000.0).1.spots[0];
        assert!(s.r.x > 80.0 && s.r.right() < WIDE, "{:?}", s.r);
    }
}
