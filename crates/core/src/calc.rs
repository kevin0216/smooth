//! The calculator inside search: `2*(3+4)`, `sqrt(2)`, `15% of 80`, `80 - 15%`.

/// `comma`: the user writes decimals with one, so `1,500` is one and a half. Everybody else means fifteen hundred.
pub fn eval(src: &str, comma: bool) -> Option<f64> {
    let s = tidy(src, comma);
    // A bare number is not a calculation.
    if number(&s).is_some() {
        return None;
    }
    value(&s)
}
/// What it comes to while it is still being written: `12*` is 12 so far, and `2*(3+4` is 14
pub fn so_far(src: &str, comma: bool) -> Option<f64> {
    let s = tidy(src, comma);
    let s = s.trim_end_matches(|c: char| c.is_whitespace() || "+-*/^(.".contains(c));
    let open = s.matches('(').count().saturating_sub(s.matches(')').count());
    number(s).or_else(|| value(&(s.to_string() + &")".repeat(open))))
}

/// The same signs for everybody, however they were typed. Input methods for Chinese and Japanese have wide ones
fn tidy(src: &str, comma: bool) -> String {
    let narrow = |c| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '×' => '*',
        '÷' => '/',
        '−' => '-',
        c => c,
    };
    let s: String = src.trim().chars().map(narrow).collect();
    let s = s.trim_end_matches('=');
    let s = if comma { s.to_string() } else { ungroup(s) };
    s.replace(',', ".").replace(" of ", "*").replace(" z ", "*")
}
fn number(s: &str) -> Option<f64> {
    s.split_whitespace().collect::<String>().parse().ok().filter(|v: &f64| v.is_finite() && spaced(s))
}
fn value(s: &str) -> Option<f64> {
    if !s.chars().any(|c| c.is_ascii_digit()) && !s.contains("pi") || !spaced(s) {
        return None;
    }
    let mut p = P { c: s.split_whitespace().flat_map(str::chars).collect(), i: 0, depth: 0 };
    let v = p.sum()?;
    (p.i == p.c.len() && v.is_finite()).then_some(v)
}

/// `5,000` → `5000`. What is not grouped in thousands stays as it is: `1,5`, `0,500`.
fn ungroup(s: &str) -> String {
    let number = |c: char| c.is_ascii_digit() || matches!(c, ',' | '.');
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(number) {
        let (before, from) = rest.split_at(at);
        let (n, after) = from.split_at(from.find(|c| !number(c)).unwrap_or(from.len()));
        let whole = n.split('.').next().unwrap_or("");
        let groups: Vec<&str> = whole.split(',').collect();
        let grouped = match groups[..] {
            [first, ref more @ ..] => !more.is_empty() && (1..=3).contains(&first.len()) && !first.starts_with('0') && more.iter().all(|g| g.len() == 3),
            _ => false,
        };
        out += before;
        out += &if grouped { whole.replace(',', "") + &n[whole.len()..] } else { n.to_string() };
        rest = after;
    }
    out + rest
}

/// Between two digits a space can only part thousands: `10 000`, but not `2 3`.
fn spaced(s: &str) -> bool {
    let other = |c: char| !c.is_ascii_digit() && c != '.';
    let words: Vec<&str> = s.split_whitespace().collect();
    words.windows(2).all(|w| {
        let (a, b) = (w[0].rsplit(other).next().unwrap_or(""), w[1].split(other).next().unwrap_or(""));
        a.is_empty() || b.is_empty() || a.len() <= 3 && !a.contains('.') && b.split('.').next().is_some_and(|b| b.len() == 3)
    })
}

pub fn show(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    // What rounds away to nothing has no sign either: `1-0.9-0.1` is a hair below zero.
    if s == "-0" { "0" } else { s }.to_string()
}

/// A shown number the way the user writes it, for reading (`1,234,567.5` or `1 234 567,5`) and for other programs
pub fn written(s: &str, comma: bool) -> (String, String) {
    let (whole, part) = s.split_once('.').unwrap_or((s, ""));
    let (sign, digits) = whole.split_at(whole.len() - whole.trim_start_matches('-').len());
    let (between, point) = if comma { ('\u{a0}', ',') } else { (',', '.') };
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(between);
        }
        out.push(c);
    }
    let part = if part.is_empty() { String::new() } else { format!("{point}{part}") };
    (out + &part, format!("{whole}{part}"))
}

struct P {
    c: Vec<char>,
    i: usize,
    depth: u32,
}

impl P {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        let ok = self.peek() == Some(c);
        self.i += ok as usize;
        ok
    }
    fn sum(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v += self.share(v)?
            } else if self.eat('-') {
                v -= self.share(v)?
            } else {
                self.depth -= 1;
                return Some(v);
            }
        }
    }
    /// What is added to `v` or taken from it: `15%` alone is that much of it
    fn share(&mut self, v: f64) -> Option<f64> {
        let from = self.i;
        let x = self.product()?;
        let alone = self.c[from..self.i].strip_suffix(&['%']).is_some_and(|n| n.iter().all(|c| c.is_ascii_digit() || *c == '.'));
        Some(if alone { v * x } else { x })
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?
            } else if self.eat('/') {
                v /= self.unary()?
            } else if self.peek() == Some('(') {
                v *= self.unary()?
            } else {
                return Some(v);
            }
        }
    }
    fn unary(&mut self) -> Option<f64> {
        let mut neg = false;
        while let Some(c @ ('-' | '+')) = self.peek() {
            neg ^= c == '-';
            self.i += 1;
        }
        let v = self.power()?;
        Some(if neg { -v } else { v })
    }
    fn power(&mut self) -> Option<f64> {
        let mut b = self.atom()?;
        while self.eat('%') {
            b /= 100.0;
        }
        if self.eat('^') {
            self.depth += 1;
            if self.depth > 64 {
                return None;
            }
            b = b.powf(self.unary()?);
            self.depth -= 1;
        }
        Some(b)
    }
    fn atom(&mut self) -> Option<f64> {
        if self.eat('(') {
            let v = self.sum()?;
            return self.eat(')').then_some(v);
        }
        let s = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            self.i += 1;
        }
        if self.i > s {
            return self.c[s..self.i].iter().collect::<String>().parse().ok();
        }
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        let name: String = self.c[s..self.i].iter().collect();
        match name.as_str() {
            "pi" => return Some(std::f64::consts::PI),
            "e" => return Some(std::f64::consts::E),
            _ => {}
        }
        if !self.eat('(') {
            return None;
        }
        let v = self.sum()?;
        if !self.eat(')') {
            return None;
        }
        Some(match name.as_str() {
            "sqrt" => v.sqrt(),
            "sin" => v.sin(),
            "cos" => v.cos(),
            "tan" => v.tan(),
            "ln" => v.ln(),
            "log" => v.log10(),
            "abs" => v.abs(),
            "round" => v.round(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn works() {
        let ok = |s: &str, v: &str| assert_eq!(eval(s, false).map(show).as_deref(), Some(v), "{s}");
        ok("2*(3+4)", "14");
        ok("2+3*4-1", "13");
        ok("-2^2", "-4");
        ok("15% of 80", "12");
        ok("1,5 * 2", "3");
        ok("0.1+0.2", "0.3");
        ok("sqrt(2)*10", "14.1421356237");
        ok("2(3)", "6");
        for bad in ["42", "disc", "3+", "1/0", "c++", "2026-", "x64"] {
            assert_eq!(eval(bad, false), None, "{bad}");
        }
        assert_eq!(eval(&"(".repeat(100_000), false), None);
        assert_eq!(eval(&"2^".repeat(100_000), false), None);
        ok("2^3^2", "512");
        ok("1-0.9-0.1", "0");
        ok("-sin(pi)", "0");
        ok("10 000 * 2", "20000");
        ok("1 000 000.5+1", "1000001.5");
        ok(" 2 * ( 3 + 4 ) ", "14");
        for bad in ["7 11", "2026 12", "10 000", "2 3*4", "4*2 3", "1.5 000+1", "1000 000+1"] {
            assert_eq!(eval(bad, false), None, "{bad}");
        }
    }
    #[test]
    fn a_share_of_what_is_before_it() {
        for (s, v) in [("80+15%", 92.0), ("80 - 15%", 68.0), ("100+10%+10%", 121.0), ("15%*80", 12.0), ("80+15%*2", 80.3), ("10%+5", 5.1), ("2*(50-50%)", 50.0)] {
            assert!((eval(s, false).unwrap() - v).abs() < 1e-9, "{s}");
        }
    }
    #[test]
    fn wide_signs_are_the_same() {
        for s in ["２＋３", "（1＋4）", "20÷4", "５×１", "8 − 3", "２ ＋ ３＝"] {
            assert_eq!(eval(s, false), Some(5.0), "{s}");
        }
        assert_eq!(eval("１，０００＋１", false), Some(1001.0));
    }
    #[test]
    fn it_can_be_read_before_it_is_finished() {
        for (s, v) in [
            ("12", Some(12.0)),
            ("12*", Some(12.0)),
            ("2*(3+4", Some(14.0)),
            ("2*(3+", Some(6.0)),
            ("sqrt(16", Some(4.0)),
            ("1 000 +", Some(1000.0)),
            ("", None),
            ("(", None),
            ("harbour", None),
            ("7 11", None),
        ] {
            assert_eq!(so_far(s, false), v, "{s}");
        }
    }
    #[test]
    fn numbers_as_the_user_writes_them() {
        for (s, point, comma) in [
            ("8", ("8", "8"), ("8", "8")),
            ("-123", ("-123", "-123"), ("-123", "-123")),
            ("-1234.5", ("-1,234.5", "-1234.5"), ("-1\u{a0}234,5", "-1234,5")),
            ("8369810", ("8,369,810", "8369810"), ("8\u{a0}369\u{a0}810", "8369810")),
            ("0.000125", ("0.000125", "0.000125"), ("0,000125", "0,000125")),
        ] {
            assert_eq!([written(s, false), written(s, true)], [point, comma].map(|(a, b)| (a.to_string(), b.to_string())), "{s}");
        }
    }
    #[test]
    fn commas() {
        for (s, point, comma) in [
            ("5,000+500", "5500", "505"),
            ("1,234.56*2", "2469.12", ""),
            ("1,000,000+1", "1000001", ""),
            ("1,00,000+1", "", ""),
            ("(2,000+1)*1,000", "2001000", "3"),
            ("1,5 * 2", "3", "3"),
            ("0,500*2", "1", "1"),
            ("1,5000*2", "3", "3"),
            ("1.234,500*2", "", ""),
            (",500*2", "1", "1"),
        ] {
            assert_eq!(eval(s, false).map(show).unwrap_or_default(), point, "{s}");
            assert_eq!(eval(s, true).map(show).unwrap_or_default(), comma, "{s} where decimals have a comma");
        }
    }
}
