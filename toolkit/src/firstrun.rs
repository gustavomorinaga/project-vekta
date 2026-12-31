//! tools/release/firstrun.py
use crate::py::*;

use crate::proc::Env;
pub const DLSS_LICENSE_URL: &str = "";
/// JOB_MEMORY: bytes for each compile job.
pub const JOB_MEMORY: u64 = 3 << 29;
/// JOB_RESERVE: bytes left for the rest of the PC.
pub const JOB_RESERVE: u64 = 4 << 30;
/// STEPS: (name, label) in order.
pub const STEPS: [(&str, &str); 0] = [];
pub fn available_ram() -> Option<u64> {
    todo!()
}
pub fn physical_cores() -> Option<usize> {
    todo!()
}
pub fn jobs_for(avail: Option<u64>, cores: Option<usize>) -> usize {
    todo!()
}
pub fn env_jobs(env: &Env) -> Option<usize> {
    todo!()
}
pub fn read_version(root: &str) -> String {
    todo!()
}
pub fn read_patchset(work: &str) -> Option<String> {
    todo!()
}
pub fn read_stamp(work: &str) -> Option<Dict> {
    todo!()
}
pub fn read_dlss(work: &str) -> Option<String> {
    todo!()
}
pub fn write_dlss(work: &str, choice: &str) -> Res<()> {
    todo!()
}
pub fn dlss_unavailable(env: &Env) -> Option<String> {
    todo!()
}
pub fn desktop_path() -> String {
    todo!()
}
pub fn desktop_entry(root: &str) -> String {
    todo!()
}
pub fn install_desktop(root: &str) -> Res<()> {
    todo!()
}
/// The home folder becomes ~ in the log (a log is meant to be attached to an issue).
pub fn redactor() -> Box<dyn Fn(&str) -> String> {
    redactor_for(&expanduser("~"), WINDOWS)
}
/// Either slash counts as a separator (CMake, Ninja and the game write C:/Users/<name> on Windows too), any number of
/// them, and on Windows the drive also matches CMake's mangled form (C_/Users/<name>) and the case is ignored, in any
/// alphabet. A longer name (/home/janet for /home/jane) is another user's and stays.
///
/// A scan by hand: regex-lite has neither look-ahead nor \b or (?i) outside ASCII, and José and Müller have homes too.
pub fn redactor_for(home: &str, windows: bool) -> Box<dyn Fn(&str) -> String> {
    const SLASH: [char; 2] = ['/', '\\'];
    let home = home.trim_end_matches(SLASH);
    if home.chars().count() <= 1 {
        return Box::new(|s| s.to_string());
    }
    // the names between the separators; the first is empty when the home starts with one
    let mut parts: Vec<String> = vec![];
    for (i, p) in home.split(SLASH).enumerate() {
        if i == 0 || !p.is_empty() {
            parts.push(p.to_string());
        }
    }
    let b = parts[0].as_bytes();
    let drive = windows && b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let last_is_word = home.chars().last().is_some_and(is_word);
    let same = move |a: char, b: char| a == b || windows && same_letter(a, b);
    // the length of the home folder's path at the start of s
    let at_start = move |s: &str| -> Option<usize> {
        let mut rest = s;
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                let next = rest.trim_start_matches(SLASH);
                if next.len() == rest.len() {
                    return None;
                }
                rest = next;
            }
            for (k, want) in part.chars().enumerate() {
                let c = rest.chars().next()?;
                if !(same(c, want) || drive && i == 0 && k == 1 && c == '_') {
                    return None;
                }
                rest = &rest[c.len_utf8()..];
            }
        }
        // "jane" goes on in "janet", not in "jane/", "jane:" or "jané"'s end. After a name that ends in a sign
        // ("Jane (PC)", "j.") nothing can go on: Python's \b missed the home there before a quote or a space.
        if last_is_word && rest.chars().next().is_some_and(is_word) {
            return None;
        }
        Some(s.len() - rest.len())
    };
    Box::new(move |s| {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            let n = match at_start(rest) {
                Some(n) => {
                    out.push('~');
                    n
                }
                None => {
                    out.push(c);
                    c.len_utf8()
                }
            };
            rest = &rest[n..];
        }
        out
    })
}
pub fn main(argv: &[String]) -> i32 {
    let _ = argv;
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linux_home() {
        let r = redactor_for("/srv/players/jane", false);
        for (text, want) in [
            ("/srv/players/jane/Games and /srv/players/janet/x", "~/Games and /srv/players/janet/x"),
            ("-I/srv/players/jane//x:/srv/players/jane", "-I~//x:~"),
            ("//srv\\players/jane\\x", "~\\x"),
            ("/srv/players/jane: no", "~: no"),
            ("/srv/players/jane\n", "~\n"),
            ("/srv/players/jané/x", "/srv/players/jané/x"),
            (
                "/srv/players/jane_2 /srv/players/Jane/x /srv/player",
                "/srv/players/jane_2 /srv/players/Jane/x /srv/player",
            ),
            ("/srv/players/srv/players/jane/x", "/srv/players~/x"),
            ("", ""),
        ] {
            assert_eq!(r(text), want, "{text}");
        }
        assert_eq!(redactor_for("/srv/players/jane//", false)("/srv/players/jane/x"), "~/x");
    }
    #[test]
    fn a_home_with_an_accent() {
        for name in ["José", "Müller", "Zoë Ñandú", "Łukasz", "Иван", "山田"] {
            let h = format!("/home/{name}");
            let r = redactor_for(&h, false);
            assert_eq!(r(&format!("'{h}' {h}/a {h}: {h}\n{h}")), "'~' ~/a ~: ~\n~", "{name}");
            assert_eq!(r(&format!("{h}é/a {h}x/a")), format!("{h}é/a {h}x/a"), "{name}");
            let w = redactor_for(&format!("C:\\Users\\{name}"), true);
            for t in [name.to_string(), name.to_uppercase(), name.to_lowercase()] {
                for p in ["C:\\Users\\", "c:/users/", "C_/Users/", "C:\\\\Users\\\\"] {
                    assert_eq!(w(&format!("\"{p}{t}\" {p}{t}\\x")), "\"~\" ~\\x", "{p}{t}");
                }
            }
        }
        // the Turkish capital dotted I, and an accent written as a letter and a mark
        assert_eq!(redactor_for("C:\\Users\\İnci", true)("c:/users/inci/x"), "~/x");
        assert_eq!(redactor_for("/home/Jose\u{301}", false)("/home/Jose\u{301}: x"), "~: x");
    }
    #[test]
    fn a_windows_home() {
        let w = redactor_for("D:\\Profiles\\jane", true);
        for t in ["D:\\Profiles\\jane\\x", "D:/Profiles/jane/x", "d:/profiles/JANE/x", "D_/Profiles/jane/x"] {
            assert_eq!(w(t), format!("~{}", &t[16..]));
        }
        assert_eq!(w("D:/Profiles/janet/x E:/Profiles/jane"), "D:/Profiles/janet/x E:/Profiles/jane");
        assert_eq!(redactor_for("\\\\nas\\homes\\jane", true)("\\\\NAS\\homes\\jane\\x"), "~\\x");
        // on Linux a drive is a plain name
        assert_eq!(redactor_for("D:/x", false)("D_/x d:/x D:/x"), "D_/x d:/x ~");
    }
    /// A name that ends in a sign: Python left it in before a quote, a colon or a space.
    #[test]
    fn a_home_that_ends_in_a_sign() {
        let w = redactor_for("C:\\Users\\Jane (PC)", true);
        assert_eq!(w("\"C:\\Users\\Jane (PC)\", C:/Users/Jane (PC): C:/Users/Jane (PC)/x"), "\"~\", ~: ~/x");
        assert_eq!(redactor_for("/home/j.", false)("/home/j. /home/j.x /home/j"), "~ ~x /home/j");
    }
    #[test]
    fn no_home() {
        for h in ["", "/", "~", "//"] {
            assert_eq!(redactor_for(h, false)("~ / a//b"), "~ / a//b");
        }
    }
}
