//! The command lines of the tools, read as Python's argparse reads them: "--opt value", "--opt=value", unambiguous
//! prefixes, "--" ends the options, a wrong line exits 2. The help text is this program's own.
use crate::errln;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Flag,
    /// One value.
    Value,
    /// nargs="?" with const="": "--rpcs3" alone gives "".
    Maybe,
    Append,
    /// --x / --no-x
    OnOff,
    Pos,
}
struct Opt {
    name: &'static str,
    kind: Kind,
    help: &'static str,
    choices: &'static [&'static str],
    number: &'static str,
    required: bool,
    group: u32,
}
pub struct Spec {
    prog: String,
    about: &'static str,
    opts: Vec<Opt>,
    groups: Vec<bool>,
}
/// The parsed line. Names are given as they were declared ("--dry-run", "path").
#[derive(Debug, Default)]
pub struct Args(BTreeMap<&'static str, Vec<String>>);
impl Args {
    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).and_then(|v| v.last()).map(String::as_str)
    }
    pub fn all(&self, name: &str) -> &[String] {
        self.0.get(name).map_or(&[], Vec::as_slice)
    }
    pub fn int(&self, name: &str) -> Option<i64> {
        self.get(name).and_then(|v| v.trim().replace('_', "").parse().ok())
    }
    pub fn float(&self, name: &str) -> Option<f64> {
        self.get(name).and_then(|v| v.trim().parse().ok())
    }
    /// --x: Some(true), --no-x: Some(false), neither: None.
    pub fn on_off(&self, name: &str) -> Option<bool> {
        self.get(name).map(|v| v == "1")
    }
}
impl Spec {
    /// `prog` names the tool as the player calls it ("vekta intake identify").
    pub fn new(prog: impl Into<String>, about: &'static str) -> Spec {
        Spec { prog: prog.into(), about, opts: vec![], groups: vec![] }
    }
    fn add(mut self, name: &'static str, kind: Kind, help: &'static str) -> Spec {
        self.opts.push(Opt { name, kind, help, choices: &[], number: "", required: kind == Kind::Pos, group: 0 });
        self
    }
    fn last(mut self, f: impl FnOnce(&mut Opt)) -> Spec {
        f(self.opts.last_mut().unwrap());
        self
    }
    pub fn flag(self, name: &'static str, help: &'static str) -> Spec {
        self.add(name, Kind::Flag, help)
    }
    pub fn opt(self, name: &'static str, help: &'static str) -> Spec {
        self.add(name, Kind::Value, help)
    }
    pub fn opt_maybe(self, name: &'static str, help: &'static str) -> Spec {
        self.add(name, Kind::Maybe, help)
    }
    pub fn append(self, name: &'static str, help: &'static str) -> Spec {
        self.add(name, Kind::Append, help)
    }
    pub fn on_off(self, name: &'static str, help: &'static str) -> Spec {
        self.add(name, Kind::OnOff, help)
    }
    pub fn pos(self, name: &'static str, help: &'static str) -> Spec {
        self.add(name, Kind::Pos, help)
    }
    // These change the option added last.
    pub fn choices(self, c: &'static [&'static str]) -> Spec {
        self.last(|o| o.choices = c)
    }
    pub fn int(self) -> Spec {
        self.last(|o| o.number = "int")
    }
    pub fn float(self) -> Spec {
        self.last(|o| o.number = "float")
    }
    pub fn required(self) -> Spec {
        self.last(|o| o.required = true)
    }
    /// The last n options exclude each other; `required`: one of them must be there.
    pub fn exclusive(mut self, n: usize, required: bool) -> Spec {
        self.groups.push(required);
        let (g, len) = (self.groups.len() as u32, self.opts.len());
        self.opts[len - n..].iter_mut().for_each(|o| o.group = g);
        self
    }

    fn label(o: &Opt) -> String {
        let v = if o.choices.is_empty() { "VALUE".to_string() } else { format!("{{{}}}", o.choices.join(",")) };
        match o.kind {
            Kind::Flag | Kind::Pos => o.name.to_string(),
            Kind::Value | Kind::Append => format!("{} {v}", o.name),
            Kind::Maybe => format!("{} [{v}]", o.name),
            Kind::OnOff => format!("{} | --no-{}", o.name, &o.name[2..]),
        }
    }
    fn usage(&self) -> String {
        let mut s = format!("usage: {} [-h]", self.prog);
        for o in &self.opts {
            let l = Self::label(o);
            s += &if o.required { format!(" {l}") } else { format!(" [{l}]") };
        }
        s
    }
    /// ap.error(text): the usage and the reason on stderr; the exit code.
    pub fn error(&self, text: &str) -> i32 {
        errln!("{}\n{}: error: {text}", self.usage(), self.prog);
        2
    }
    /// Err holds the exit code: 0 after --help, 2 after a wrong line.
    pub fn parse(&self, argv: &[String]) -> Result<Args, i32> {
        match self.read(argv) {
            Ok(Some(a)) => Ok(a),
            Ok(None) => {
                crate::outln!("{}\n\n{}\n", self.usage(), self.about);
                for o in &self.opts {
                    crate::outln!("  {:<28} {}", Self::label(o), o.help);
                }
                Err(0)
            }
            Err(e) => Err(self.error(&e)),
        }
    }
    fn read(&self, argv: &[String]) -> Result<Option<Args>, String> {
        let mut a = Args::default();
        let mut pos = self.opts.iter().filter(|o| o.kind == Kind::Pos);
        let mut only_pos = false;
        let mut extra: Vec<&str> = vec![];
        let mut i = 0;
        // a value never starts with "-", unless it is "-" alone, a negative number or holds a space (argparse)
        let value = |s: &str| {
            !s.starts_with('-') || s == "-" || s.parse::<f64>().is_ok() || (s.contains(' ') && !s.contains('='))
        };
        while i < argv.len() {
            let s = argv[i].as_str();
            i += 1;
            if !only_pos && s == "--" {
                only_pos = true;
                continue;
            }
            if only_pos || value(s) {
                match pos.next() {
                    Some(o) => {
                        Self::check(o, s)?;
                        a.0.insert(o.name, vec![s.to_string()]);
                    }
                    None => extra.push(s),
                }
                continue;
            }
            if s == "-h" || s == "--help" {
                return Ok(None);
            }
            let (name, inline) = match s.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (s, None),
            };
            let Some((o, on)) = self.find(name)? else {
                extra.push(s);
                continue;
            };
            let got = match o.kind {
                Kind::Flag | Kind::OnOff if inline.is_some() => {
                    return Err(format!(
                        "argument {}: ignored explicit argument {}",
                        o.name,
                        crate::py::repr(&inline.unwrap())
                    ));
                }
                Kind::Flag => String::new(),
                Kind::OnOff => if on { "1" } else { "0" }.into(),
                _ => match inline {
                    Some(v) => v,
                    None if i < argv.len() && argv[i] != "--" && value(&argv[i]) => {
                        i += 1;
                        argv[i - 1].clone()
                    }
                    None if o.kind == Kind::Maybe => String::new(),
                    None => return Err(format!("argument {}: expected one argument", o.name)),
                },
            };
            if !(o.kind == Kind::Maybe && got.is_empty()) {
                Self::check(o, &got)?;
            }
            if o.group > 0
                && let Some(b) = self.opts.iter().find(|b| b.group == o.group && b.name != o.name && a.has(b.name))
            {
                return Err(format!("argument {}: not allowed with argument {}", o.name, b.name));
            }
            let v = a.0.entry(o.name).or_default();
            if o.kind != Kind::Append {
                v.clear();
            }
            v.push(got);
        }
        let missing: Vec<&str> = self.opts.iter().filter(|o| o.required && !a.has(o.name)).map(|o| o.name).collect();
        if !missing.is_empty() {
            return Err(format!("the following arguments are required: {}", missing.join(", ")));
        }
        for (g, _) in self.groups.iter().enumerate().filter(|g| *g.1) {
            let names: Vec<&str> = self.opts.iter().filter(|o| o.group == g as u32 + 1).map(|o| o.name).collect();
            if !names.iter().any(|n| a.has(n)) {
                return Err(format!("one of the arguments {} is required", names.join(" ")));
            }
        }
        if !extra.is_empty() {
            return Err(format!("unrecognized arguments: {}", extra.join(" ")));
        }
        Ok(Some(a))
    }
    fn find(&self, name: &str) -> Result<Option<(&Opt, bool)>, String> {
        let mut near = vec![];
        for o in self.opts.iter().filter(|o| o.kind != Kind::Pos) {
            let no = if o.kind == Kind::OnOff { format!("--no-{}", &o.name[2..]) } else { String::new() };
            for (full, on) in [(o.name, true), (no.as_str(), false)] {
                if full == name {
                    return Ok(Some((o, on)));
                }
                if name.len() > 2 && full.starts_with(name) {
                    near.push((o, on, full.to_string()));
                }
            }
        }
        if near.len() > 1 {
            let l: Vec<String> = near.iter().map(|n| n.2.clone()).collect();
            return Err(format!("ambiguous option: {name} could match {}", l.join(", ")));
        }
        Ok(near.pop().map(|n| (n.0, n.1)))
    }
    fn check(o: &Opt, v: &str) -> Result<(), String> {
        let bad = match o.number {
            "int" => v.trim().replace('_', "").parse::<i64>().is_err(),
            "float" => v.trim().parse::<f64>().is_err(),
            _ => false,
        };
        if bad {
            return Err(format!("argument {}: invalid {} value: {}", o.name, o.number, crate::py::repr(v)));
        }
        if !o.choices.is_empty() && !o.choices.contains(&v) {
            let l: Vec<String> = o.choices.iter().map(|c| c.to_string()).collect();
            return Err(format!(
                "argument {}: invalid choice: {} (choose from {})",
                o.name,
                crate::py::repr(v),
                l.join(", ")
            ));
        }
        Ok(())
    }
}
/// The sub-command of a tool that has some (ap.add_subparsers(required=True)): its name and the rest of the line.
pub fn sub<'a>(prog: &str, about: &str, argv: &'a [String], names: &[&str]) -> Result<(&'a str, &'a [String]), i32> {
    let usage = format!("usage: {prog} [-h] {{{}}} ...", names.join(","));
    match argv.first().map(String::as_str) {
        Some("-h" | "--help") => {
            crate::outln!("{usage}\n\n{about}");
            Err(0)
        }
        Some(n) if names.contains(&n) => Ok((n, &argv[1..])),
        Some(n) => {
            errln!(
                "{usage}\n{prog}: error: argument cmd: invalid choice: {} (choose from {})",
                crate::py::repr(n),
                names.join(", ")
            );
            Err(2)
        }
        None => {
            errln!("{usage}\n{prog}: error: the following arguments are required: cmd");
            Err(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spec() -> Spec {
        Spec::new("t", "about")
            .pos("path", "")
            .opt("--jobs", "")
            .int()
            .opt_maybe("--rpcs3", "")
            .append("--title", "")
            .on_off("--desktop", "")
            .opt("--dlss", "")
            .choices(&["accept", "decline"])
            .flag("--a1", "")
            .flag("--a2", "")
            .exclusive(2, false)
    }
    fn go(line: &str) -> Result<Args, String> {
        let v: Vec<String> = line.split_whitespace().map(String::from).collect();
        spec().read(&v).map(Option::unwrap)
    }
    #[test]
    fn lines() {
        let a = go("--rpcs3 --jo=3 p --title x --title y --no-desktop --dl accept").unwrap();
        assert_eq!((a.get("path"), a.int("--jobs"), a.get("--rpcs3")), (Some("p"), Some(3), Some("")));
        assert_eq!((a.all("--title").len(), a.on_off("--desktop"), a.get("--dlss")), (2, Some(false), Some("accept")));
        assert_eq!(go("p --rpcs3 d").unwrap().get("--rpcs3"), Some("d"));
        for (bad, want) in [
            ("", "the following arguments are required: path"),
            ("p --jobs x", "argument --jobs: invalid int value: 'x'"),
            ("p --jobs", "argument --jobs: expected one argument"),
            ("p --a1 --a2", "argument --a2: not allowed with argument --a1"),
            ("p --zz", "unrecognized arguments: --zz"),
            ("p --d", "ambiguous option: --d could match --desktop, --dlss"),
            ("p --dlss x", "argument --dlss: invalid choice: 'x' (choose from accept, decline)"),
        ] {
            assert_eq!(go(bad).unwrap_err(), want);
        }
    }
}
