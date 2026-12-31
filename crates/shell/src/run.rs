//! The Run box under Win+R: what it offers while somebody types, and running it
use crate::app::App;
use crate::jobs;
use crate::state::*;
use crate::ui::g;
use crate::views::topic;
use crate::win;
use smooth_core::config::Edge;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::quickadd::narrow;
use smooth_core::run::{self, Origin};
use smooth_core::search;
use smooth_platform as os;
use smooth_platform::run::Trouble;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// how many rows Page Up and Page Down go
const PAGE: usize = 5;

/// what a line does, if it means something here
fn act(st: &State, line: &str, admin: bool) -> Option<Act> {
    let program = run::command(line).and_then(|c| crate::search::program(st, &c).map(|p| Act::Run(p, c.args, admin)));
    let open = |h: os::files::Hit| Act::Url(h.path);
    program.or_else(|| match run::path(line) {
        _ if line.is_empty() => None,
        Some(p) => os::run::at(&p).map(open),
        None if run::address(line) => Some(Act::Url(line.into())),
        None => os::run::at_home(line).map(open).or_else(|| search::as_url(line).map(Act::Url)),
    })
}
/// The same, and the line as it was understood: wide letters come from an input method that was still on
fn meant(st: &State, line: &str, admin: bool) -> Option<(String, Act)> {
    [line.trim().to_string(), narrow(line.trim())].into_iter().find_map(|l| act(st, &l, admin).map(|a| (l, a)))
}
/// What stands for a line: the icon of its program, its folder or its file, or a sign. No disk is asked for this
fn picture(st: &State, line: &str) -> IconRef {
    let near = |p: String| Some(os::util::expand(&p)).filter(|p| os::run::near(p));
    let program = run::command(line).and_then(|c| match run::path(&c.program) {
        Some(p) => c.named().then_some(p).and_then(near),
        None => c.files().iter().find_map(|name| st.programs.get(name)).cloned().and_then(near),
    });
    match (program, run::path(line)) {
        (Some(p), _) => IconRef::App(p),
        (None, Some(p)) => near(p).map_or(IconRef::Glyph(g::FOLDER), IconRef::File),
        (None, None) if run::address(line) || search::as_url(line).is_some() => IconRef::Glyph(g::GLOBE),
        (None, None) => IconRef::Glyph(g::WINDOW),
    }
}
/// whether a line starts a program, as far as anybody here knows. Others open the same way for an administrator
pub fn program(l: &Offer) -> bool {
    matches!(l.icon, IconRef::App(_) | IconRef::Glyph(g::WINDOW))
}
/// look up what goes with what has been typed, and what Enter does
pub fn offer(st: &mut State) {
    let typed = st.run.typed.trim();
    let all = run::offers(&st.run.typed, &st.run.before, st.programs.keys().map(String::as_str), &st.run.folder.1);
    let rows: Vec<Offer> = all.into_iter().map(|(text, origin)| Offer { icon: picture(st, &text), text, origin }).collect();
    // What can be run as it was typed needs no help
    st.run.likely = match meant(st, typed, false) {
        Some(_) => rows.iter().position(|l| l.text.to_lowercase() == typed.to_lowercase()),
        None => rows.first().filter(|l| l.origin != Origin::Similar).map(|_| 0),
    };
    st.run.rows = rows;
}

impl App {
    pub fn open_run(&mut self) {
        self.st.run = RunBox { before: os::run::history().commands(), ..Default::default() };
        self.st.drafts.insert(Field::Run, TextBox::default());
        self.set_field(Some(Field::Run));
        self.edited(Field::Run);
        jobs::programs(&self.link);
    }
    /// something else has been typed
    pub fn line_typed(&mut self) {
        let typed = self.st.draft(Field::Run).to_string();
        let folder = run::inside(&typed).map(|i| i.1).unwrap_or_default();
        if self.st.run.folder.0 != folder {
            if !folder.is_empty() {
                jobs::folder(&self.link, folder.clone());
            }
            self.st.run.folder = (folder, vec![]);
        }
        let r = &mut self.st.run;
        (r.typed, r.chosen, r.pointed, r.trouble, r.asked) = (typed, None, None, None, None);
        self.reveal = true;
        self.offer_again();
    }
    /// More is known about what has been typed. What was chosen already stays where it is
    pub fn offer_again(&mut self) {
        if self.panel() == Some(&What::Run) && self.st.run.chosen.is_none() {
            offer(&mut self.st);
            self.dirty |= topic::SEARCH;
        }
    }
    /// the keyboard in the box; `false` if a key means nothing there
    pub fn run_key(&mut self, k: VIRTUAL_KEY, shift: bool) -> bool {
        if self.panel() != Some(&What::Run) || self.focus.is_some() || self.shown.menu.is_some() {
            return false;
        }
        let by = if matches!(k, VK_PRIOR | VK_NEXT) { PAGE } else { 1 };
        // The first row is next to the line, which is next to the bar
        let further = matches!(k, VK_UP | VK_PRIOR) == (self.st.cfg.bar.edge == Edge::Bottom);
        match k {
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                let r = &self.st.run;
                // The line itself comes before all of them
                let at = r.chosen.map_or(0, |i| i + 1);
                let to = if further { (at + by).min(r.rows.len()) } else { at.saturating_sub(by) };
                self.choose_line(to.checked_sub(1));
                true
            }
            VK_TAB if !shift => self.complete_line(),
            _ => false,
        }
    }
    /// The line says what this row says, or again what was typed
    fn choose_line(&mut self, to: Option<usize>) {
        let r = &mut self.st.run;
        if r.chosen != to {
            r.chosen = to;
            let line = to.and_then(|i| r.rows.get(i)).map_or(&r.typed, |l| &l.text);
            self.st.drafts.insert(Field::Run, TextBox::new(line));
            self.reveal = true;
            self.dirty |= topic::SEARCH | topic::EDIT;
        }
    }
    /// type the rest of what the line is going to say; `false` if there is nothing more to it
    fn complete_line(&mut self) -> bool {
        let r = &self.st.run;
        let Some(l) = r.rows.get(r.on().unwrap_or(0)) else { return false };
        let mut line = l.text.clone();
        let sign = line.chars().rev().find(|c| matches!(c, '\\' | '/'));
        let folder = match l.origin {
            Origin::Inside(folder) => folder,
            _ => run::path(&line).and_then(|p| os::run::at(&p)).is_some_and(|h| h.folder && os::run::near(&h.path)),
        };
        if let Some(sign) = sign.filter(|s| folder && !line.ends_with(*s)) {
            // It goes on in there
            line.push(sign);
        }
        if line == self.st.draft(Field::Run) {
            return false;
        }
        self.st.drafts.insert(Field::Run, TextBox::new(&line));
        self.dirty |= topic::EDIT;
        self.edited(Field::Run);
        true
    }
    /// run what the line says, or what it is going to say
    pub fn run_line(&mut self) {
        match self.st.run.on() {
            Some(i) => self.run_row(i, false),
            None => self.run_this(self.st.draft(Field::Run).trim().to_string(), false),
        }
    }
    pub fn run_row(&mut self, i: usize, admin: bool) {
        if let Some(l) = self.st.run.rows.get(i) {
            self.run_this(l.text.clone(), admin);
        }
    }
    fn run_this(&mut self, line: String, admin: bool) {
        // Shift is the short way, Ctrl+Shift is for those who know the box of Windows, and Ctrl alone does it in Start
        let admin = admin || win::held(VK_SHIFT) || win::held(VK_CONTROL);
        if self.st.run.asked.is_some() {
            return;
        }
        if let Some((line, act)) = meant(&self.st, &line, admin) {
            self.remember(line);
            return self.act(act, self.keyboard());
        }
        // Nobody here knows it, but Windows may
        let line = narrow(&line);
        if let Some(c) = run::command(&line) {
            self.st.run.asked = Some(line.clone());
            self.expect();
            jobs::ask(&self.link, line, c, admin);
        }
    }
    /// Windows has run a line, or knows nothing of the kind either
    pub fn ran(&mut self, line: String, how: Result<(), Trouble>) {
        if how.is_ok() {
            self.remember(line.clone());
        }
        // In the meantime something else may have been typed
        if self.panel() != Some(&What::Run) || self.st.run.asked.as_ref() != Some(&line) {
            return;
        }
        self.st.run.asked = None;
        let says = match how {
            Ok(()) => return self.close(false),
            Err(Trouble::Unknown) => Some(tr("“{}” was not found").replace("{}", &line)),
            Err(Trouble::Other) => Some(tr("That did not work").into()),
            Err(Trouble::Cancelled) => None,
        };
        self.expect_nothing();
        self.st.run.trouble = says;
        self.dirty |= topic::SEARCH;
    }
    fn remember(&self, line: String) {
        // Automatic checks leave nothing behind in the list of Windows
        if !self.run.hands_off {
            os::util::thread("remember", move || os::run::remember(&line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state(before: &[&str]) -> State {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.programs = ["cmd.exe", "cmdkey.exe", "notepad.exe", "control.exe", "services.msc"].iter().map(|n| (n.to_string(), format!(r"C:\Windows\System32\{n}"))).collect();
        st.run.before = before.iter().map(|b| b.to_string()).collect();
        st
    }
    /// what is offered for a line, and which of it Enter runs
    fn typed(st: &mut State, line: &str) -> (Vec<String>, Option<usize>) {
        st.run.typed = line.into();
        offer(st);
        (st.run.rows.iter().map(|l| l.text.clone()).collect(), st.run.likely)
    }
    #[test]
    fn enter_repeats_the_last_line_and_completes_others() {
        let mut st = state(&["cmd", "control userpasswords2", r"C:\Users"]);
        assert_eq!(typed(&mut st, "").1, Some(0));
        assert_eq!(typed(&mut st, "cm"), (vec!["cmd".to_string()], Some(0)));
        // This is a program itself, and nobody asked for the users
        assert_eq!(typed(&mut st, "control"), (vec!["control userpasswords2".to_string()], None));
        assert_eq!(typed(&mut st, "CMD"), (vec!["cmd".to_string()], Some(0)));
        assert_eq!(typed(&mut st, "notpead"), (vec!["notepad".to_string()], None), "a guess has to be chosen");
        assert_eq!(typed(&mut state(&[]), ""), (vec![], None));
    }
    #[test]
    fn a_line_is_a_program_a_place_or_an_address() {
        let st = state(&[]);
        let runs = |line: &str, admin| match meant(&st, line, admin) {
            Some((line, Act::Run(program, args, admin))) => Some((line, program.rsplit_once('\\').unwrap().1.to_string(), args, admin)),
            _ => None,
        };
        for (typed, line, program, args) in [("cmd", "cmd", "cmd.exe", ""), (" cmd.exe /k dir ", "cmd.exe /k dir", "cmd.exe", "/k dir"), ("ｃｍｄ　/k dir", "cmd /k dir", "cmd.exe", "/k dir")] {
            assert_eq!(runs(typed, false), Some((line.to_string(), program.to_string(), args.to_string(), false)), "{typed}");
        }
        assert!(runs("services.msc", true).is_some_and(|r| r.3));
        let means = |line: &str| meant(&st, line, false).map(|m| m.1);
        for (line, opens) in [
            (r"C:\Windows", r"C:\Windows"),
            ("%windir%/win.ini", r"C:\Windows\win.ini"),
            (r"\\server\share", r"\\server\share"),
            ("ms-settings:display", "ms-settings:display"),
            ("example.com/a", "https://example.com/a"),
            (r#""C:\Windows"#, r"C:\Windows"),
        ] {
            assert!(matches!(means(line), Some(Act::Url(u)) if u.eq_ignore_ascii_case(opens)), "{line}");
        }
        // Only Windows can tell
        assert!(["nowhere to be found", r"C:\nowhere", "shell:nowhere", ""].iter().all(|line| means(line).is_none()));
    }
    #[test]
    fn a_line_has_the_picture_of_what_it_starts() {
        let st = state(&[]);
        assert_eq!(picture(&st, "cmd /k dir"), IconRef::App(r"C:\Windows\System32\cmd.exe".into()));
        assert_eq!(picture(&st, r"c:\nowhere\at all.exe"), IconRef::App(r"C:\nowhere\at all.exe".into()));
        assert_eq!(picture(&st, r"C:\Users"), IconRef::File(r"C:\Users".into()));
        assert_eq!([picture(&st, r"\\server\share"), picture(&st, "shell:startup")], [g::FOLDER; 2].map(IconRef::Glyph));
        assert_eq!([picture(&st, "example.com"), picture(&st, "mailto:me@example.com")], [g::GLOBE; 2].map(IconRef::Glyph));
        assert_eq!(picture(&st, "something else"), IconRef::Glyph(g::WINDOW));
    }
}
