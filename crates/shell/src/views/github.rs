//! The panel of GitHub: whose page it is, and for somebody who has signed in, what is going on there.
use super::bar::{level_color, utc};
use super::home::ago;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::{Painter, Shared};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::date::{moment, Date};
use smooth_core::github::{on_day, Deed, News, Pull, Stage};
use smooth_core::i18n::{comma, pair, tr};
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
/// each of the buttons on a notification, what is between two of them, all three, and how round they are
const BUTTON: f32 = 28.0;
const BETWEEN: f32 = 4.0;
const BUTTONS: f32 = 3.0 * BUTTON + 2.0 * BETWEEN;
const ROUND: f32 = 8.0;
/// so many weeks are in the graph, and so much is between two days
const WEEKS: i64 = 24;
const GAP: f32 = 3.0;
/// the letters in the bubble of a day, and one of its lines
const SAID: f32 = 12.5;
const LINE: f32 = 20.0;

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
    to: Act,
    /// the id of a notification, and whether that is kept
    news: Option<(&'a str, bool)>,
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
    Row { glyph: Some(g::MERGE), col, title: &p.title, repo: &p.repo, number: Some(p.number), word, at: &p.at, to: Act::Url(p.page()), news: None }
}
fn news<'a>(n: &'a News, kept: bool, c: &Palette) -> Row<'a> {
    let glyph = Some(match n.kind.as_str() {
        "PullRequest" => g::MERGE,
        "Release" => g::TAG,
        "Discussion" => g::CHAT,
        "Commit" => g::CODE,
        "RepositoryVulnerabilityAlert" | "RepositoryDependabotAlertsThread" => g::SHIELD,
        _ => g::BELL,
    });
    let glyph = glyph.filter(|_| n.kind != "Issue");
    Row { glyph, col: c.accent, title: &n.title, repo: &n.repo, number: None, word: n.why(), at: &n.at, to: Act::News(n.id.clone(), Deed::Open), news: Some((&n.id, kept)) }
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
    let told = st.github_list().into_iter();
    let told = told.map(|all| List { name: tr("Notifications"), none: tr("No notifications"), more: News::all(), rows: all.into_iter().map(|(n, kept)| news(n, kept, c)).collect() });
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

/// The days in the graph, each with its week and its place in there, counted from the first one
pub fn days(st: &State) -> Vec<(i64, i64, (Date, u8, u32))> {
    let today = st.today();
    let first = today.week_start(st.first_day()).add(-(WEEKS - 1) * 7);
    let shown = st.github.iter().filter(|d| (first..=today).contains(&d.0));
    shown.map(|d| (d.0.days() - first.days(), *d)).map(|(n, d)| (n / 7, n % 7, d)).collect()
}
pub fn graph(ui: &mut Ui, a: &mut Rect) {
    let (st, c) = (ui.st, ui.c);
    let pitch = (a.w + GAP) / WEEKS as f32;
    let area = a.cut_top(7.0 * pitch).offset(-GAP / 2.0, -GAP / 2.0);
    for (week, day, (date, level, n)) in days(st) {
        // Nobody falls between two days
        let r = rect(area.x + week as f32 * pitch, area.y + day as f32 * pitch, pitch, pitch);
        let square = r.inset(GAP / 2.0, GAP / 2.0);
        ui.p.fill(square, 3.4, level_color(&c, level));
        let (title, rows) = told(st, date, n);
        let rows: Vec<_> = rows.into_iter().filter_map(|(name, n)| Some(pair(name, n.filter(|n| *n > 0)?))).collect();
        let s = ui.spot(r, &aloud(&title, &rows.join(comma())), 4.4, Act::Contributions(date));
        (s.lit, s.outlined) = (square.inset(-1.0, -1.0), true);
    }
}
/// What there is to say about a day: how much was done, and how much of each kind. A number that is missing is on its way
fn told(st: &State, day: Date, n: u32) -> (String, Vec<(&'static str, Option<u32>)>) {
    let kinds = st.kinds(day, n);
    // Something may have come since the graph was asked for
    let n = kinds.map_or(n, |k| k.sum().max(n));
    let names = [tr("Commits"), tr("Pull requests"), tr("Issues"), tr("Code reviews")];
    let rows = match kinds {
        _ if n == 0 => vec![],
        Some(k) => {
            let other = Some((tr("Other"), n - k.sum())).filter(|o| o.1 > 0);
            names.into_iter().zip([k.commits, k.pulls, k.issues, k.reviews]).chain(other).map(|(name, n)| (name, Some(n))).collect()
        }
        None if st.github_mute => vec![],
        None => names.map(|name| (name, None)).to_vec(),
    };
    (on_day(n, &st.day_and_month(day)), rows)
}
fn about(st: &State, day: Date) -> (String, Vec<(&'static str, Option<u32>)>) {
    told(st, day, st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2))
}
pub fn bubble_size(st: &State, sh: &Shared, day: Date) -> (f32, f32) {
    let (title, rows) = about(st, day);
    let wide = |t: &str, weight| sh.measure(t, SAID, weight, None).0;
    let row = rows.iter().map(|(name, n)| wide(name, 400) + 24.0 + wide(&n.unwrap_or(100).to_string(), 600)).fold(0.0, f32::max);
    let below = if rows.is_empty() { 0.0 } else { rows.len() as f32 * LINE + 6.0 };
    (wide(&title, 400).max(row).ceil() + 24.0, 30.0 + below)
}
pub fn bubble(ui: &mut Ui, day: Date) {
    let c = ui.c;
    let (title, rows) = about(ui.st, day);
    let mut a = ui.p.area().inset(12.0, 0.0);
    ui.text(&title, a.cut_top(30.0), SAID, 400, c.text);
    for (name, n) in rows {
        let mut r = a.cut_top(LINE);
        let (n, col) = (n.map_or("…".into(), |n| n.to_string()), if n.is_some_and(|n| n > 0) { c.text } else { c.faint });
        ui.right(&n, r.cut_right(ui.p.measure(&n, SAID, 600) + 1.0), SAID, 600, col);
        ui.text(name, r, SAID, 400, c.dim);
    }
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
    let mut buttons = rect(q.right() - BUTTONS, r.cy() - BUTTON / 2.0, BUTTONS, BUTTON);
    let beside = q.w - BUTTONS - 10.0;
    let (kept, out) = x.news.map_or((false, false), |(id, kept)| (kept, ui.st.github_at.iter().flatten().any(|at| at == id)));
    if out {
        q.w = beside;
    }
    let (mut top, below) = (rect(q.x, q.y + 4.0, q.w, 19.0), rect(q.x, q.y + 23.0, q.w, 17.0));
    if !out {
        ui.right(&when, top.cut_right(ui.p.measure(&when, 11.5, 400) + 4.0), 11.5, 400, c.faint);
        if kept {
            top.cut_right(5.0);
            ribbon(ui.p, top.cut_right(9.0), 11.0, true, c.accent);
        }
        top.cut_right(8.0);
    }
    let (full, short) = (about(x.repo), about(x.repo.rsplit('/').next().unwrap_or_default()));
    ui.p.verbatim(|| {
        ui.text(x.title, top, 13.0, 600, c.text);
        // Without the owner, if there is no room for both
        ui.text(if ui.p.measure(&full, 12.0, 400) < below.w { &full } else { &short }, below, 12.0, 400, c.dim);
    });
    // It has less room as soon as somebody points at it
    let cut = ui.p.measure(x.title, 13.0, 600) > if x.news.is_some() { top.w.min(beside) } else { top.w };
    let s = ui.spot(r.inset(0.0, 1.0), &aloud(x.title, &full), 12.0, x.to);
    s.detail = when;
    s.tip = cut.then(|| x.title.into());
    let Some((id, kept)) = x.news else { return };
    let keep = if kept { tr("Remove from saved") } else { tr("Save on this PC") };
    for (deed, name) in [(Deed::Done, tr("Mark as done")), (Deed::Unsubscribe, tr("Unsubscribe")), (Deed::Keep, keep)] {
        let b = buttons.cut_left(BUTTON);
        buttons.cut_left(BETWEEN);
        if out {
            ui.plate(b, ROUND, c.track);
            ui.p.stroke(b, ROUND, 1.0, c.line);
            match deed {
                Deed::Done => ui.p.icon(g::CHECK, b, 14.0, c.text),
                Deed::Unsubscribe => ui.p.icon(g::SILENT, b, 14.0, c.text),
                _ => ribbon(ui.p, b, 14.0, kept, if kept { c.accent } else { c.text }),
            }
        }
        // They come right after their row, also for somebody who cannot see them
        let s = ui.spot(b, &pair(name, x.title), ROUND, Act::News(id.into(), deed));
        (s.tip, s.unseen) = (Some(name.into()), !out);
    }
}
/// the ribbon that marks a page in a book. There is no such glyph
fn ribbon(p: &Painter, r: Rect, size: f32, full: bool, col: Color) {
    let k = size / 14.0;
    let all = [(-4.5, -4.6), (-3.5, -5.6), (3.5, -5.6), (4.5, -4.6), (4.5, 5.6), (0.0, 2.3), (-4.5, 5.6), (-4.5, -4.6)].map(|(x, y)| (r.cx() + x * k, r.cy() + y * k));
    if full {
        p.shape(&all, col);
    }
    p.line(&all, 1.1 * k, col);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use crate::views::widgets;
    use smooth_core::config::Island;
    use smooth_core::date::DAY;
    use smooth_core::github::Kinds;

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
        let one = |id: usize| serde_json::json!({ "id": id.to_string(), "subject": { "title": "Notes", "type": "Release" }, "reason": "subscribed", "updated_at": at(1), "repository": { "full_name": "ada/notes" } });
        st.github_news = News::read(&serde_json::Value::from((1..=news).map(one).collect::<Vec<_>>()).to_string());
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
            let (buttons, rows): (Vec<_>, Vec<_>) = rows.into_iter().partition(|s| s.unseen);
            assert_eq!((rows.len() as u64, buttons.len()), (2 + pulls + news as u64, 3 * news), "the two headings lead somewhere too");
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
        let st = ada(vec![pull(7, Stage::Open, 40), pull(6, Stage::Draft, 9), pull(5, Stage::Merged, 2)], 1);
        let (_, out, mut rows) = shown(&easel, &st, 1000.0);
        rows.retain(|s| !s.unseen);
        let page = |id: &String| st.github_list().unwrap().into_iter().find(|n| n.0.id == *id).unwrap().0.page.clone();
        let to = |s: &Spot| match &s.act {
            Act::Url(u) => u.clone(),
            Act::News(id, Deed::Open) => page(id),
            _ => String::new(),
        };
        let to = |s: &Spot| to(s).trim_start_matches("https://github.com/").to_string();
        assert_eq!(rows.iter().map(to).collect::<Vec<_>>(), ["pulls", "ada/engine/pull/7", "ada/engine/pull/6", "ada/engine/pull/5", "notifications", "ada/notes/releases"]);
        assert_eq!(
            rows.iter().map(|s| (s.label.as_str(), s.detail.as_str())).collect::<Vec<_>>()[1..4],
            [("Faster. ada/engine #7", "40 days"), ("Faster. ada/engine #6 · Draft", "9 days"), ("Faster. ada/engine #5 · Merged", "2 days")]
        );
        assert_eq!((to(&out.spots[0]), out.spots[0].detail.as_str()), ("ada".into(), "Ada Nowak. ada"));
    }

    #[test]
    fn a_notification_has_its_buttons_out_while_somebody_is_on_it() {
        let easel = Easel::new();
        let mut st = ada(vec![pull(7, Stage::Open, 40)], 3);
        st.github_kept.turn("ada", &st.github_news.as_ref().unwrap()[2].clone());
        for at in [[None, None], [Some("2"), None], [None, Some("2")], [Some("1"), Some("3")], [Some("4"), None]] {
            st.github_at = at.map(|a| a.map(String::from));
            let (_, out, all) = shown(&easel, &st, 1000.0);
            let all = &all[3..];
            assert_eq!(all.len(), 12);
            for (row, id) in all.chunks(4).zip(["1", "2", "3"]) {
                let [r, buttons @ ..] = row else { unreachable!() };
                assert!(row.iter().zip([Deed::Open, Deed::Done, Deed::Unsubscribe, Deed::Keep]).all(|(s, d)| matches!(&s.act, Act::News(of, deed) if of == id && *deed == d)));
                assert!(!r.unseen && buttons.iter().all(|b| b.unseen != at.contains(&Some(id))), "{id} {at:?}");
                assert!(buttons.iter().all(|b| b.r.x > r.r.cx() && b.r.right() < r.r.right() && b.r.y > r.r.y && b.r.bottom() < r.r.bottom()));
                assert!(buttons.windows(2).all(|b| b[0].r.right() < b[1].r.x));
                let keep = if id == "3" { "Remove from saved" } else { "Save on this PC" };
                assert!(buttons.iter().zip(["Mark as done", "Unsubscribe", keep]).all(|(b, name)| b.label == format!("{name}: Notes") && b.tip.as_deref() == Some(name)));
            }
            assert!(out.spots.iter().all(|s| !s.unseen));
        }
    }

    #[test]
    fn what_is_kept_is_there_without_github() {
        let easel = Easel::new();
        let mut st = ada(vec![], 2);
        let all = st.github_news.take().unwrap();
        let rows = |st: &State| shown(&easel, st, 1000.0).2.iter().filter(|s| matches!(s.act, Act::News(_, Deed::Open))).count();
        assert_eq!(rows(&st), 0);
        st.github_kept.turn("ada", &all[1]);
        assert_eq!(rows(&st), 1);
        st.github_gone.insert("2".into(), all[1].at.clone());
        assert_eq!(rows(&st), 0, "it is done");
        st.github_gone.clear();
        st.github_account = Some("grace".into());
        assert_eq!(rows(&st), 0, "that is somebody else's");
    }

    #[test]
    fn the_pointer_is_always_on_one_of_the_days() {
        let easel = Easel::new();
        let mut st = ada(vec![], 0);
        let (today, begun) = (st.today(), st.today().week_start(st.first_day()));
        st.github = (0..=200).map(|n| (today.add(n - 200), 1, n as u32 % 3)).collect();
        let ((w, _), out, _) = shown(&easel, &st, 1000.0);
        let all: Vec<_> = out.spots.iter().filter_map(|s| if let Act::Contributions(d) = s.act { Some((d, s)) } else { None }).collect();
        let first = begun.add(-7 * (WEEKS - 1));
        assert!(all.iter().map(|d| d.0).eq((0..=today.days() - first.days()).map(|n| first.add(n))), "the weeks before, and what there is of this one");
        for (i, (day, s)) in all.iter().enumerate() {
            let (r, lit) = (s.r, s.lit);
            assert!(lit.w > 10.0 && lit.x > r.x && lit.right() < r.right() && lit.y > r.y && lit.bottom() < r.bottom() && r.x > 8.0 && r.right() < w - 8.0, "{r:?} {lit:?}");
            let near = |a: f32, b: f32| (a - b).abs() < 0.01;
            assert!(all.get(i + 7).is_none_or(|n| near(n.1.r.x, r.right()) && near(n.1.r.y, r.y)), "there is no gap before the next week");
            assert!(i % 7 == 6 || all.get(i + 1).is_none_or(|n| near(n.1.r.y, r.bottom()) && near(n.1.r.x, r.x)), "nor before the next day");
            assert!(s.label.ends_with(&format!("ontributions on {}.", st.day_and_month(*day))) || s.label.starts_with("1 contribution on "), "{}", s.label);
        }
    }

    #[test]
    fn a_day_says_how_much_there_is_of_each_kind() {
        let easel = Easel::new();
        let mut st = ada(vec![], 0);
        let day = Date::new(2026, 12, 30);
        let mut says = |n: u32, kinds: Option<(u32, [u32; 4])>, mute: bool| {
            st.github = vec![(day, 1, n)];
            st.github_kinds = kinds.map(|(of, [commits, pulls, issues, reviews])| (day, (of, Kinds { commits, pulls, issues, reviews }))).into_iter().collect();
            st.github_mute = mute;
            let (title, rows) = about(&st, day);
            let size = bubble_size(&st, &smooth_compose::Gfx::fonts().unwrap(), day);
            assert!(size.1 == if rows.is_empty() { 30.0 } else { 36.0 + LINE * rows.len() as f32 } && size.0 > 150.0);
            assert!(easel.draw(&st, screen(1000.0), size, |ui| bubble(ui, day)).spots.is_empty(), "nobody can reach it");
            (title, rows.into_iter().map(|(name, n)| n.map_or(format!("{name} …"), |n| format!("{name} {n}"))).collect::<Vec<_>>().join(", "))
        };
        let (title, rows) = says(3, Some((3, [2, 1, 0, 0])), false);
        assert_eq!((title.as_str(), rows.as_str()), ("3 contributions on December 30th.", "Commits 2, Pull requests 1, Issues 0, Code reviews 0"));
        assert_eq!(says(4, Some((4, [2, 1, 0, 0])), false).1, "Commits 2, Pull requests 1, Issues 0, Code reviews 0, Other 1", "such as a new repository");
        assert_eq!(says(3, Some((3, [4, 1, 0, 0])), false).0, "5 contributions on December 30th.", "there were more by then");
        let waits = "Commits …, Pull requests …, Issues …, Code reviews …";
        assert_eq!((says(3, None, false).1, says(5, Some((3, [2, 1, 0, 0])), false).1), (waits.into(), waits.into()), "what is known is out of date in the second one");
        assert_eq!(says(3, None, true).1, "", "nobody waits for what does not come");
        assert_eq!(says(0, None, false), ("No contributions on December 30th.".into(), String::new()));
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
