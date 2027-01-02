//! What the pages of quick settings about the battery, Thunderbolt and the mobile network tell: facts under headings.
use super::bar::temperature;
use crate::state::*;
use crate::ui::*;
use smooth_core::cellular::{Carrier, Role};
use smooth_core::charge::{Cell, Offer, Pace, Partner, Port};
use smooth_core::i18n::{decimal_comma, pair, percent, tr};
use smooth_core::thunderbolt::{Device, Link, Router};
use smooth_core::{rect, Rect};

const TITLE: f32 = 28.0;
const FACT: f32 = 27.0;
/// above and below the facts
const EDGE: f32 = 8.0;
const GAP: f32 = 8.0;
const TILE: f32 = 68.0;
const TILES: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    #[default]
    Plain,
    Faint,
    Warn,
}

type Fact = (String, String, Tone);

/// facts that belong together
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    /// at the other end of the title
    pub note: String,
    pub facts: Vec<Fact>,
    /// more of them, in a second column
    pub beside: Vec<Fact>,
    /// voltages of a charger, and whether it is this one
    pub offers: Vec<(Offer, bool)>,
}
impl Group {
    pub fn new(title: impl Into<String>) -> Group {
        Group { title: title.into(), ..Default::default() }
    }
    pub fn fact(&mut self, what: impl Into<String>, is: impl Into<String>) {
        self.toned(what, is, Tone::Plain);
    }
    pub fn toned(&mut self, what: impl Into<String>, is: impl Into<String>, tone: Tone) {
        self.facts.push((what.into(), is.into(), tone));
    }
    fn rows(&self) -> usize {
        self.facts.len().max(self.beside.len())
    }
    fn height(&self) -> f32 {
        let facts = if self.rows() == 0 { 0.0 } else { EDGE * 2.0 + self.rows() as f32 * FACT + GAP };
        let title = if self.title.is_empty() { 0.0 } else { TITLE };
        title + facts + self.offers.len().div_ceil(TILES) as f32 * (TILE + GAP)
    }
}
pub fn height(all: &[Group]) -> f32 {
    all.iter().map(Group::height).sum()
}

pub fn draw(ui: &mut Ui, mut a: Rect, all: &[Group]) {
    let c = ui.c;
    for g in all {
        if !g.title.is_empty() {
            let mut line = a.cut_top(TITLE).inset(4.0, 0.0);
            if !g.note.is_empty() {
                ui.right(&g.note, line.cut_right(ui.p.measure(&g.note, 12.5, 400) + 1.0), 12.5, 400, c.dim);
            }
            ui.text(&g.title, line, 12.5, 600, c.dim);
        }
        if g.rows() > 0 {
            let card = a.cut_top(EDGE * 2.0 + g.rows() as f32 * FACT);
            a.cut_top(GAP);
            ui.card(card);
            let columns = card.inset(14.0, EDGE).columns(if g.beside.is_empty() { 1 } else { 2 }, 24.0);
            for (mut r, facts) in columns.into_iter().zip([&g.facts, &g.beside]) {
                for (what, is, tone) in facts {
                    let mut line = r.cut_top(FACT);
                    ui.text(what, line.cut_left(ui.p.measure(what, 13.0, 400) + 12.0), 13.0, 400, c.dim);
                    let ink = match tone {
                        Tone::Plain => c.text,
                        Tone::Faint => c.faint,
                        Tone::Warn => c.warn,
                    };
                    let value = || ui.right(is, line, 13.0, 600, ink);
                    // What every language calls the same, such as an address, keeps its digits as well
                    if what.is_ascii() {
                        ui.p.verbatim(value)
                    } else {
                        value()
                    }
                }
            }
            let title: String = [&g.title, &g.note].into_iter().filter(|s| !s.is_empty()).map(|s| format!("{s}. ")).collect();
            let all: Vec<_> = g.facts.iter().chain(&g.beside).map(|(what, is, _)| pair(what, is)).collect();
            ui.reading(card, &(title + &all.join(", ")));
        }
        for row in g.offers.chunks(TILES) {
            for ((o, on), r) in row.iter().zip(a.cut_top(TILE).columns(TILES, GAP)) {
                if *on {
                    ui.chosen(r, 13.0, 0.24)
                } else {
                    ui.plate(r, 13.0, c.card)
                }
                let line = |y: f32, h: f32| rect(r.x + 4.0, r.y + y, r.w - 8.0, h);
                ui.center(&volts(o), line(9.0, 20.0), 14.5, 600, c.text);
                ui.center(&amount(o.ma, 2, "A"), line(29.0, 15.0), 11.5, 400, c.dim);
                ui.center(&amount(o.mw, 1, "W"), line(44.0, 15.0), 11.5, 400, c.dim);
            }
            a.cut_top(GAP);
        }
    }
}

fn volts(o: &Offer) -> String {
    let (from, to) = o.mv;
    let to = amount(to, 1, "V");
    if from == o.mv.1 {
        to
    } else {
        format!("{}–{to}", thousandth(from, 1))
    }
}
fn port_name(i: usize) -> String {
    tr("Port {}").replace("{}", &(i + 1).to_string())
}

/// the battery, what charges it, and the USB-C ports
pub fn battery(st: &State) -> Vec<Group> {
    let c = &st.charge;
    // The only one is what the whole page is called after
    let name = |i: usize| if c.cells.len() > 1 { format!("{} {}", tr("Battery"), i + 1) } else { String::new() };
    let mut all: Vec<_> = c.cells.iter().enumerate().map(|(i, x)| cell(st, name(i), x)).collect();
    let plugged = st.battery.is_some_and(|b| b.plugged);
    let mut charger = Group::new(tr("Charger"));
    match c.charger() {
        Some(i) => {
            let p = &c.ports[i];
            charger.fact(tr("Connection"), if c.ports.len() > 1 { format!("USB-C · {}", port_name(i)) } else { "USB-C".into() });
            if let Some(mw) = p.most() {
                charger.fact(tr("At most"), amount(mw, 1, "W"));
            }
            match p.pace {
                Some(Pace::Normal) => charger.fact(tr("Speed"), tr("Normal")),
                Some(Pace::Slow) => charger.toned(tr("Speed"), tr("Slow"), Tone::Warn),
                Some(Pace::Trickle) => charger.toned(tr("Speed"), tr("Very slow"), Tone::Warn),
                None => {}
            }
        }
        // It has a plug of its own, and those tell nothing
        None if plugged => {
            charger.fact(tr("Connection"), tr("Power adapter"));
            charger.toned(tr("At most"), tr("Unknown"), Tone::Faint);
        }
        None => charger.toned(tr("Connection"), tr("Nothing connected"), Tone::Faint),
    }
    all.push(charger);
    let talks = |p: &&Port| !p.offers.is_empty();
    let many = c.ports.iter().filter(talks).count() > 1;
    for (i, p) in c.ports.iter().enumerate().filter(|(_, p)| talks(p)) {
        all.push(delivery(p, if many { format!("USB Power Delivery · {}", port_name(i)) } else { "USB Power Delivery".into() }));
    }
    if c.ports.len() > 1 || c.ports.len() == 1 && c.charger().is_none() {
        let mut g = Group::new(tr("USB-C ports"));
        for (i, p) in c.ports.iter().enumerate() {
            let (name, tone) = partner(p);
            // What it gives away; what comes in is above
            let mw = p.most().filter(|_| !p.takes && p.partner != Partner::Nothing);
            g.toned(port_name(i), mw.map_or(name.to_string(), |mw| format!("{name} · {}", amount(mw, 1, "W"))), tone);
        }
        all.push(g);
    }
    all
}
fn cell(st: &State, title: String, c: &Cell) -> Group {
    let mut g = Group::new(title);
    let charging = st.battery.is_some_and(|b| b.charging);
    match c.flow {
        Some(w) if w > 0 || w == 0 && charging => g.fact(tr("Charging with"), amount(w as u32, 1, "W")),
        Some(w) if w < 0 => g.fact(tr("Uses now"), amount(w.unsigned_abs(), 1, "W")),
        // Full, and the charger does all the work
        _ => {}
    }
    let of = |v: Option<u32>, all: Option<u32>| match (v, all) {
        (Some(v), Some(all)) if !c.relative => Some(format!("{} / {}", thousandth(v, 1), amount(all, 1, "Wh"))),
        _ => None,
    };
    if let Some(s) = of(c.left, c.full) {
        g.fact(tr("Charge"), s);
    }
    if let Some(h) = c.health() {
        g.fact(tr("Health"), [Some(percent(h)), of(c.full, c.designed)].into_iter().flatten().collect::<Vec<_>>().join(" · "));
    }
    if let Some(n) = c.cycles {
        g.fact(tr("Charge cycles"), n.to_string());
    }
    if let Some(mv) = c.millivolts {
        g.fact(tr("Voltage"), amount(mv, 2, "V"));
    }
    if let Some(t) = c.temperature {
        g.fact(tr("Temperature"), temperature(st, t));
    }
    // Some makers write their name into both
    let maker = Some(c.maker.as_str()).filter(|m| !c.model.to_lowercase().starts_with(&m.to_lowercase()));
    let model = [maker, Some(&c.model)].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let model: Vec<_> = [model.as_str(), &c.kind].into_iter().filter(|s| !s.is_empty()).collect();
    if !model.is_empty() {
        g.fact(tr("Model"), model.join(" · "));
    }
    if let Some(d) = c.made {
        g.fact(tr("Made"), st.month_year(d));
    }
    g
}
/// what both sides have agreed on, and what else there would have been
fn delivery(p: &Port, title: String) -> Group {
    let mut g = Group::new(title);
    if let Some(c) = p.contract {
        g.fact(tr("Agreed on"), [amount(c.mv, 2, "V"), amount(c.ma, 2, "A"), amount(c.mw(), 1, "W")].join(" · "));
    }
    let role = p.host.map(|h| if h { tr("Host") } else { tr("Device") });
    g.fact(tr("Role"), [Some(if p.takes { tr("Takes power") } else { tr("Gives power") }), role].into_iter().flatten().collect::<Vec<_>>().join(" · "));
    let used = p.contract.map(|c| c.at);
    g.offers = p.offers.iter().enumerate().filter(|(_, o)| o.mw > 0).map(|(i, o)| (*o, used == Some(i))).collect();
    g
}
fn partner(p: &Port) -> (&'static str, Tone) {
    match p.partner {
        Partner::Nothing => (tr("Nothing connected"), Tone::Faint),
        // Power banks take either side
        _ if p.takes => (tr("Charger"), Tone::Plain),
        Partner::Device => (tr("Device"), Tone::Plain),
        Partner::Host => (tr("Computer"), Tone::Plain),
        Partner::Cable => (tr("Only a cable"), Tone::Faint),
        Partner::Headphones => (tr("Headphones"), Tone::Plain),
        Partner::Debug => (tr("Accessory"), Tone::Plain),
    }
}

/// what people call it, if one of the controllers may be called so
pub fn family(st: &State) -> &'static str {
    let all = &st.thunderbolt.controllers;
    if all.is_empty() || all.iter().any(|c| c.name() != "USB4") {
        "Thunderbolt"
    } else {
        "USB4"
    }
}
/// names of the controllers; an older one is only there while something is connected to it
pub fn names(st: &State) -> String {
    let mut all: Vec<_> = st.thunderbolt.controllers.iter().map(|c| c.name()).collect();
    all.dedup();
    if all.is_empty() {
        all.push(family(st));
    }
    all.join(" · ")
}
/// what is connected, or what is wrong
pub fn connected(st: &State) -> (String, Tone) {
    let t = &st.thunderbolt;
    if let Some(n) = t.problem() {
        return (problem(n), Tone::Warn);
    }
    let all: Vec<_> = t.devices().map(device_name).collect();
    match all.as_slice() {
        [] if t.controllers.iter().all(|c| c.router.is_some()) => (tr("Nothing connected").into(), Tone::Faint),
        // Older drivers do not tell
        [] => (tr("Ready").into(), Tone::Faint),
        [one] => (one.clone(), Tone::Plain),
        [one, more @ ..] => (format!("{one} +{}", more.len()), Tone::Plain),
    }
}
/// with the number that people find in Windows and on the web
fn problem(n: u32) -> String {
    tr("Problem (code {})").replace("{}", &n.to_string())
}
/// the controllers for Thunderbolt and USB4, each with its devices
pub fn thunderbolt(st: &State) -> Vec<Group> {
    let t = &st.thunderbolt;
    let mut all = vec![];
    for (i, c) in t.controllers.iter().enumerate() {
        let several = t.controllers.len() > 1;
        let mut g = Group::new(if several { format!("{} · {}", tr("Controller {}").replace("{}", &(i + 1).to_string()), c.name()) } else { String::new() });
        match c.router.iter().map(|r| r.problem).chain([c.problem]).find(|n| *n > 0) {
            Some(n) => g.toned(tr("Status"), problem(n), Tone::Warn),
            None => g.fact(tr("Status"), tr("Ready")),
        }
        if let Some(r) = &c.router {
            router(&mut g, r);
        }
        if !c.driver.is_empty() {
            g.fact(tr("Driver"), &c.driver);
        }
        if let Some(on) = t.guarded {
            g.fact(tr("Memory access protection"), if on { tr("On") } else { tr("Off") });
        }
        all.push(g);
        for d in &c.devices {
            let mut g = Group::new(device_name(d));
            if d.router.problem > 0 {
                g.toned(tr("Status"), problem(d.router.problem), Tone::Warn);
            }
            if d.computer {
                g.fact(tr("Connection"), tr("Network"));
            }
            if let Some(l) = &d.router.link {
                g.fact(tr("Speed"), speed(l));
            }
            if let Some(o) = d.behind.and_then(|i| c.devices.get(i)) {
                g.fact(tr("Connected to"), device_name(o));
            }
            router(&mut g, &d.router);
            all.push(g);
        }
    }
    all
}
fn router(g: &mut Group, r: &Router) {
    if r.old || r.version.is_some() {
        g.fact(tr("Version"), generation(r));
    }
    let name = r.name();
    if !name.is_empty() && name != g.title {
        g.fact(tr("Model"), name);
    }
    if !r.firmware.is_empty() {
        g.fact(tr("Firmware"), &r.firmware);
    }
    if let Some((used, all)) = r.screens {
        g.fact(tr("Screens"), format!("{used} / {all}"));
    }
}
fn generation(r: &Router) -> String {
    match r.version {
        _ if r.old => "Thunderbolt 3".into(),
        Some((a, b)) => format!("USB4 {a}.{b}"),
        None => "USB4".into(),
    }
}
fn device_name(d: &Device) -> String {
    let name = d.router.name();
    if !name.is_empty() {
        name
    } else if d.computer {
        tr("Computer").into()
    } else {
        generation(&d.router)
    }
}
/// all lanes together, and what they are made of
fn speed(l: &Link) -> String {
    let unit = tr("Gb/s");
    if l.down == l.up {
        format!("{} {unit} · {} × {}", l.down * l.lane, l.down, l.lane)
    } else {
        format!("↓ {} · ↑ {} {unit}", l.down * l.lane, l.up * l.lane)
    }
}

/// the addresses, and all carriers with how well they are heard
pub fn cellular(st: &State) -> Vec<Group> {
    let c = &st.cellular;
    let mut own = Group::default();
    for a in &c.addresses {
        own.fact(if a.is_ipv4() { "IPv4" } else { "IPv6" }, a.to_string());
    }
    if !c.access_point.is_empty() {
        own.fact("APN", &c.access_point);
    }
    [own].into_iter().filter(|g| g.rows() > 0).chain(c.carriers.iter().map(carrier)).collect()
}
fn carrier(c: &Carrier) -> Group {
    let name = match c.band {
        _ if c.nr => "5G".into(),
        Some(n) => format!("LTE B{n}"),
        None => "LTE".into(),
    };
    let mut g = Group::new(c.mhz.map_or(name.clone(), |n| format!("{name} · {n} {}", tr("MHz"))));
    g.note = match c.role {
        Role::Main => tr("Primary").into(),
        Role::Active => tr("Active").into(),
        Role::Waiting => tr("Standby").into(),
    };
    match c.cell {
        Some(id) if c.nr => g.fact("NCI", id.to_string()),
        Some(id) => {
            g.fact("CI", id.to_string());
            // The mast, and which of its cells it is
            g.fact("eNB:CID", format!("{}:{}", id >> 8, id & 0xff));
        }
        None => {}
    }
    if let Some(n) = c.area {
        g.fact("TAC", n.to_string());
    }
    if let Some(n) = c.pci {
        g.fact("PCI", n.to_string());
    }
    if let Some(n) = c.channel {
        let channel = (if c.nr { "NR-ARFCN" } else { "EARFCN" }.into(), n.to_string(), Tone::Plain);
        // Where there is room for it
        if c.cell.is_some() { &mut g.beside } else { &mut g.facts }.push(channel);
    }
    if let Some(w) = c.width {
        g.fact(tr("Bandwidth"), amount((w * 1000.0) as u32, 1, "MHz"));
    }
    for (what, level, unit) in [("RSSI", c.rssi, "dBm"), ("RSRP", c.rsrp, "dBm"), ("RSRQ", c.rsrq, "dB"), ("SNR", c.snr, "dB")] {
        if let Some(v) = level {
            let s = if unit == "dB" { format!("{v:.1}") } else { format!("{v:.0}") };
            let s = if decimal_comma() { s.replace('.', ",") } else { s };
            g.beside.push((what.into(), format!("{s} {}", tr(unit)), Tone::Plain));
        }
    }
    if let Some(t) = c.advance {
        g.beside.push(("TA".into(), format!("{t} {}", tr("µs")), Tone::Plain));
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::charge::{Charge, Contract};
    use smooth_core::thunderbolt::{Controller, Thunderbolt};
    use smooth_platform::power::Battery;

    fn state(plugged: bool, cells: Vec<Cell>, ports: Vec<Port>) -> State {
        let mut st = crate::ui::tests::state();
        st.battery = Some(Battery { percent: 60, charging: plugged, plugged, saver: false, minutes: None });
        st.charge = Charge { cells, ports };
        st
    }
    fn old() -> Cell {
        Cell {
            maker: "Acme".into(),
            model: "A1".into(),
            kind: "Li-ion".into(),
            designed: Some(50000),
            full: Some(45000),
            left: Some(27000),
            cycles: Some(310),
            millivolts: Some(11520),
            flow: Some(-8240),
            ..Default::default()
        }
    }
    fn charger() -> Port {
        let offers = vec![Offer::read(100 << 10 | 300), Offer::read(400 << 10 | 225)];
        Port { partner: Partner::Host, takes: true, host: Some(false), contract: Contract::read(2 << 28 | 200 << 10, &offers), offers, pace: Some(Pace::Slow), ..Default::default() }
    }
    fn said(all: &[Fact]) -> Vec<String> {
        all.iter().map(|(what, is, _)| format!("{what}: {is}")).collect()
    }
    fn lines(g: &Group) -> Vec<String> {
        said(&g.facts)
    }

    #[test]
    fn a_battery_tells_what_it_knows() {
        let all = battery(&state(false, vec![old()], vec![]));
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["", "Charger"]);
        assert_eq!(lines(&all[0]), ["Uses now: 8.2 W", "Charge: 27 / 45 Wh", "Health: 90% · 45 / 50 Wh", "Charge cycles: 310", "Voltage: 11.52 V", "Model: Acme A1 · Li-ion"]);
        assert_eq!(lines(&all[1]), ["Connection: Nothing connected"]);
        let shares = battery(&state(false, vec![Cell { relative: true, model: "ACME A1".into(), ..old() }], vec![]));
        assert_eq!(lines(&shares[0])[1], "Health: 90%", "its numbers are not watt hours");
        assert_eq!(lines(&shares[0])[4], "Model: ACME A1 · Li-ion");
        let warm = battery(&state(false, vec![Cell { temperature: Some(31.4), ..old() }], vec![]));
        assert_eq!(lines(&warm[0])[5], "Temperature: 31 °C");
        assert_eq!(battery(&state(false, vec![old(), old()], vec![]))[1].title, "Battery 2");
        let mut full = state(true, vec![Cell { flow: Some(0), ..old() }], vec![]);
        assert_eq!(lines(&battery(&full)[0])[0], "Charging with: 0 W", "it waits for its turn");
        full.battery.as_mut().unwrap().charging = false;
        assert_eq!(lines(&battery(&full)[0])[0], "Charge: 27 / 45 Wh");
        assert!(battery(&state(false, vec![Cell::default()], vec![]))[0].facts.is_empty());
    }
    #[test]
    fn a_charger_tells_what_was_agreed_on() {
        let all = battery(&state(true, vec![Cell { flow: Some(17700), ..old() }], vec![Port::default(), charger()]));
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["", "Charger", "USB Power Delivery", "USB-C ports"]);
        assert_eq!(lines(&all[0])[0], "Charging with: 17.7 W");
        assert_eq!(lines(&all[1]), ["Connection: USB-C · Port 2", "At most: 45 W", "Speed: Slow"]);
        assert_eq!(lines(&all[2]), ["Agreed on: 20 V · 2 A · 40 W", "Role: Takes power · Device"]);
        assert_eq!(all[2].offers.iter().map(|o| (volts(&o.0), o.1)).collect::<Vec<_>>(), [("5 V".into(), false), ("20 V".into(), true)]);
        assert_eq!(lines(&all[3]), ["Port 1: Nothing connected", "Port 2: Charger"]);
    }
    #[test]
    fn a_plug_of_its_own_tells_nothing() {
        let all = battery(&state(true, vec![old()], vec![Port { partner: Partner::Device, plain: 3000, ..Default::default() }]));
        assert_eq!(lines(&all[1]), ["Connection: Power adapter", "At most: Unknown"]);
        assert_eq!(lines(&all[2]), ["Port 1: Device · 15 W"]);
        assert_eq!(battery(&state(true, vec![], vec![charger()])).len(), 2, "the only port is the charger's");
    }
    fn controller(devices: Vec<Device>) -> Controller {
        let own = Router { maker: "INTEL".into(), model: "Gen12".into(), version: Some((1, 0)), firmware: "18.3".into(), screens: Some((1, 2)), ..Default::default() };
        Controller { chip: (0x8086, 0x463e), driver: "Microsoft 10.0".into(), router: Some(own), devices, ..Default::default() }
    }
    fn dock() -> Device {
        let router = Router { maker: "Acme".into(), model: "Dock".into(), version: Some((2, 0)), firmware: "41.2".into(), link: Link::read(2, 8), ..Default::default() };
        Device { router, ..Default::default() }
    }
    fn plugged_in(controllers: Vec<Controller>, guarded: Option<bool>) -> State {
        let mut st = state(false, vec![], vec![]);
        st.thunderbolt = Thunderbolt { controllers, guarded };
        st
    }
    #[test]
    fn a_controller_tells_what_it_is() {
        let st = plugged_in(vec![controller(vec![])], Some(true));
        let all = thunderbolt(&st);
        assert_eq!((all.len(), all[0].title.as_str()), (1, ""));
        let own = ["Status: Ready", "Version: USB4 1.0", "Model: INTEL Gen12", "Firmware: 18.3", "Screens: 1 / 2", "Driver: Microsoft 10.0", "Memory access protection: On"];
        assert_eq!(lines(&all[0]), own);
        assert_eq!((names(&st).as_str(), connected(&st)), ("Thunderbolt 4", ("Nothing connected".into(), Tone::Faint)));
        let older = Controller { chip: (0x8086, 0x15eb), router: None, ..controller(vec![]) };
        let st = plugged_in(vec![older, Controller { chip: (0x1b21, 0x2425), ..controller(vec![]) }], None);
        let all = thunderbolt(&st);
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Controller 1 · Thunderbolt 3", "Controller 2 · USB4"]);
        assert_eq!(lines(&all[0]), ["Status: Ready", "Driver: Microsoft 10.0"]);
        assert_eq!((names(&st).as_str(), connected(&st).0.as_str()), ("Thunderbolt 3 · USB4", "Ready"), "nobody knows what is connected to the first one");
    }
    #[test]
    fn a_controller_may_be_gone_while_its_page_is_open() {
        let st = plugged_in(vec![], Some(true));
        assert_eq!((names(&st).as_str(), connected(&st).0.as_str(), thunderbolt(&st).len()), ("Thunderbolt", "Nothing connected", 0));
    }
    #[test]
    fn what_is_connected_tells_how_fast_it_is() {
        let disk = Router { maker: "Acme".into(), old: true, link: Link::read(4, 2), ..Default::default() };
        let nameless = Device { router: Router { version: Some((1, 0)), ..Default::default() }, behind: Some(1), ..Default::default() };
        let st = plugged_in(vec![controller(vec![dock(), Device { router: disk, behind: Some(0), ..Default::default() }, nameless])], None);
        let all = thunderbolt(&st);
        assert_eq!(all[1..].iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Acme Dock", "Acme", "USB4 1.0"]);
        assert_eq!(lines(&all[1]), ["Speed: ↓ 120 · ↑ 40 Gb/s", "Version: USB4 2.0", "Firmware: 41.2"]);
        assert_eq!(lines(&all[2]), ["Speed: 40 Gb/s · 2 × 20", "Connected to: Acme Dock", "Version: Thunderbolt 3"]);
        assert_eq!(connected(&st), ("Acme Dock +2".into(), Tone::Plain));
        let st = plugged_in(vec![Controller { chip: (0x1022, 0x162e), ..controller(vec![Device { computer: true, ..Default::default() }]) }], None);
        assert_eq!((thunderbolt(&st)[1].title.as_str(), lines(&thunderbolt(&st)[1])), ("Computer", vec!["Connection: Network".into()]));
        assert_eq!((family(&st), connected(&st).0.as_str()), ("USB4", "Computer"));
    }
    #[test]
    fn a_problem_is_said_where_it_is_and_above() {
        let mut broken = dock();
        broken.router.problem = 43;
        let mut st = plugged_in(vec![controller(vec![broken])], None);
        assert_eq!((lines(&thunderbolt(&st)[0])[0].as_str(), lines(&thunderbolt(&st)[1])[0].as_str()), ("Status: Ready", "Status: Problem (code 43)"));
        assert_eq!(connected(&st), ("Problem (code 43)".into(), Tone::Warn));
        st.thunderbolt.controllers[0].problem = 10;
        assert_eq!(lines(&thunderbolt(&st)[0])[0], "Status: Problem (code 10)");
        assert_eq!(connected(&st).0, "Problem (code 10)");
    }
    #[test]
    fn a_range_of_voltages_is_one_offer() {
        assert_eq!(volts(&Offer::read(3 << 30 | 210 << 17 | 33 << 8 | 60)), "3.3–21 V");
    }
    #[test]
    fn a_carrier_tells_where_it_is_and_how_well_it_is_heard() {
        let main = Carrier {
            width: Some(20.0),
            pci: Some(101),
            cell: Some(66051 << 8 | 13),
            area: Some(4660),
            rssi: Some(-39.4),
            rsrp: Some(-66.1),
            rsrq: Some(-9.5),
            snr: Some(16.0),
            advance: Some(2),
            ..Carrier::lte(1300)
        };
        let g = carrier(&main);
        assert_eq!((g.title.as_str(), g.note.as_str()), ("LTE B3 · 1800 MHz", "Primary"));
        assert_eq!(lines(&g), ["CI: 16909069", "eNB:CID: 66051:13", "TAC: 4660", "PCI: 101", "Bandwidth: 20 MHz"]);
        assert_eq!(said(&g.beside), ["EARFCN: 1300", "RSSI: -39 dBm", "RSRP: -66 dBm", "RSRQ: -9.5 dB", "SNR: 16.0 dB", "TA: 2 µs"]);
        let g = carrier(&Carrier { role: Role::Waiting, width: Some(1.4), pci: Some(101), rsrp: Some(-75.5), ..Carrier::lte(2850) });
        assert_eq!((g.title.as_str(), g.note.as_str()), ("LTE B7 · 2600 MHz", "Standby"));
        assert_eq!((lines(&g), said(&g.beside)), (vec!["PCI: 101".into(), "EARFCN: 2850".into(), "Bandwidth: 1.4 MHz".into()], vec!["RSRP: -76 dBm".into()]));
        let g = carrier(&Carrier { role: Role::Active, cell: Some(16909069), ..Carrier::nr(633984) });
        assert_eq!((g.title.as_str(), g.note.as_str()), ("5G · 3510 MHz", "Active"));
        assert_eq!((lines(&g), said(&g.beside)), (vec!["NCI: 16909069".into()], vec!["NR-ARFCN: 633984".into()]));
        assert_eq!(carrier(&Carrier::default()).title, "LTE", "nothing is known but this");
    }
    #[test]
    fn a_mobile_network_begins_with_the_addresses() {
        let mut st = state(false, vec![], vec![]);
        assert_eq!(cellular(&st), [], "nobody has looked yet");
        st.cellular.carriers = vec![Carrier::lte(1300), Carrier::lte(2850)];
        assert_eq!(cellular(&st).iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["LTE B3 · 1800 MHz", "LTE B7 · 2600 MHz"]);
        st.cellular.addresses = ["192.0.2.17", "2001:db8::3f28"].map(|a| a.parse().unwrap()).into();
        st.cellular.access_point = "internet".into();
        let all = cellular(&st);
        assert_eq!((all.len(), lines(&all[0])), (3, vec!["IPv4: 192.0.2.17".into(), "IPv6: 2001:db8::3f28".into(), "APN: internet".into()]));
    }
    #[test]
    fn a_page_is_as_high_as_what_it_tells() {
        let mut g = Group::new("x");
        assert_eq!(height(&[g.clone(), g.clone()]), 2.0 * TITLE);
        g.fact("a", "b");
        let one = height(&[g.clone()]);
        assert_eq!(height(&[Group { title: String::new(), ..g.clone() }]), one - TITLE);
        g.beside = g.facts.clone();
        assert_eq!(height(&[g.clone()]), one, "the second column has room");
        assert_eq!(height(&[Group { beside: vec![Fact::default(); 3], ..g.clone() }]), one + 2.0 * FACT);
        g.offers = vec![(Offer::read(1), false); 4];
        assert_eq!(height(&[g.clone()]), one + TILE + GAP);
        g.offers.push((Offer::read(1), false));
        assert_eq!(height(&[g]), one + 2.0 * (TILE + GAP));
    }
}
