//! tools/release/https_open.py: the port's own HTTPS requests (fetch_toolchain, precheck, version_check, rpcs3_disc),
//! with a certificate check that works on every PC.
//!
//! The roots are Mozilla's, built in (webpki-roots), and the system's (rustls-native-certs: Windows' ROOT store, the
//! system's bundle on Linux, or SSL_CERT_FILE and SSL_CERT_DIR), for a PC whose proxy or antivirus signs with its own.
//!
//! What failed in Python on Windows (seen 2026-12-28) cannot happen here. Python trusted what is in ROOT and in the CA
//! store; CA held an expired "ISRG Root X2" signed by ISRG Root X1, OpenSSL prefers a certificate of its trusted set
//! to the one the server sends, and github.com (whose chain goes through ISRG Root X2 since 2026-12-26) failed with
//! "certificate has expired". Here
//! - nothing opens the CA store: rustls-native-certs reads ROOT alone, and only its certificates still in their dates;
//! - a root is only a name and a public key to webpki (a trust anchor), never a certificate whose dates or issuer are
//!   looked at: even that expired copy, taken as a root, would vouch for the same key as the good one;
//! - webpki tries every path from the server's certificate to a root, not the first one it can build.
//!
//! The Python also asked Windows itself (WinHTTP) for the address when a root was missing, because Windows adds many
//! public roots to ROOT only when one of its own programs meets them. That is left out: those are the public roots,
//! and Mozilla's list is always here. The roots this program can still miss are private ones (a company's), which
//! Windows does not fetch on demand either.
use crate::proc::Env;
use crate::py::*;
use rustls::CertificateError as Bad;
use std::io::{self, Read};
use std::time::Duration;
use ureq::http::Uri;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

const REDIRECTS: usize = 10;

pub struct Response {
    pub status: u16,
    /// Content-Length, when the server said it.
    pub length: Option<u64>,
    pub body: Box<dyn std::io::Read>,
}
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Response({}, {:?})", self.status, self.length)
    }
}
/// urlopen: redirects followed, a status of 400 or more is an error (HTTPError, "HTTP Error 404: Not Found").
/// timeout: for the connection and for each read, as a socket timeout.
pub fn urlopen(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Res<Response> {
    let env = Env::os();
    open(false, url, headers, timeout, &|s, h| proxy_for(s, h, &env, &system_proxy), &system_roots)
}
/// urlopen of a HEAD request: whether the server answers, nothing of the page (docs/PRIVACY.md).
pub fn head(url: &str, headers: &[(&str, &str)], timeout: Duration) -> Res<()> {
    let env = Env::os();
    open(true, url, headers, timeout, &|s, h| proxy_for(s, h, &env, &system_proxy), &system_roots).map(|_| ())
}
type ProxyFor<'a> = &'a dyn Fn(&str, &str) -> Option<String>;
type Roots<'a> = &'a dyn Fn() -> Vec<Certificate<'static>>;

fn system_roots() -> Vec<Certificate<'static>> {
    // an unreadable certificate in the store does not cost the others
    rustls_native_certs::load_native_certs().certs.iter().map(|c| Certificate::from_der(c).to_owned()).collect()
}
fn open(
    head: bool,
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
    proxy: ProxyFor,
    native: Roots,
) -> Res<Response> {
    let mut url = url.to_string();
    for _ in 0..=REDIRECTS {
        let r = one(head, &url, headers, timeout, proxy, native)?;
        let status = r.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && let Some(to) = r.headers().get("location")
        {
            url = urljoin(&url, to.as_bytes());
            if !url.starts_with("https://") && !url.starts_with("http://") {
                let t = format!("HTTP Error {status}: Redirection to url '{url}' is not allowed");
                return Err(Error::new("HTTPError", t));
            }
            continue;
        }
        if !(200..300).contains(&status) {
            let why = r.status().canonical_reason().unwrap_or("");
            return Err(Error::new("HTTPError", format!("HTTP Error {status}: {why}")));
        }
        let length = r.headers().get("content-length").and_then(|v| v.to_str().ok()?.trim().parse().ok());
        return Ok(Response { status, length, body: Box::new(Body(r.into_body().into_reader())) });
    }
    Err(Error::new("HTTPError", "HTTP Error 310: too many redirects"))
}
/// One request, no redirect followed. A server whose certificate does not lead to a Mozilla root gets a second,
/// equally full check against the system's roots, read only then (reading Windows' store takes a while).
fn one(
    head: bool,
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
    proxy: ProxyFor,
    native: Roots,
) -> Res<ureq::http::Response<ureq::Body>> {
    let uri: Uri = url.parse().map_err(|_| Error::new("ValueError", format!("unknown url type: {}", repr(url))))?;
    let Some(host) = uri.host() else {
        return Err(Error::new("ValueError", format!("unknown url type: {}", repr(url))));
    };
    let proxy = match proxy(uri.scheme_str().unwrap_or(""), host) {
        Some(p) => Some(ureq::Proxy::new(&p).map_err(|e| url_error(e, host))?),
        None => None,
    };
    let go = |roots: RootCerts| {
        let agent = ureq::Agent::config_builder()
            .tls_config(TlsConfig::builder().root_certs(roots).build())
            .proxy(proxy.clone())
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_connect(Some(timeout))
            .timeout_per_read(Some(timeout))
            .timeout_per_write(Some(timeout))
            .accept(ureq::config::AutoHeaderValue::None)
            .accept_encoding("identity")
            .build()
            .new_agent();
        let mut r = if head { agent.head(url) } else { agent.get(url) };
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        r.call()
    };
    match go(RootCerts::WebPki) {
        Ok(r) => Ok(r),
        Err(e)
            if matches!(
                certificate_error(&e),
                Some(Bad::UnknownIssuer | Bad::Expired | Bad::ExpiredContext { .. })
            ) =>
        {
            let certs = native();
            if certs.is_empty() {
                return Err(url_error(e, host));
            }
            go(RootCerts::new_with_certs(&certs)).map_err(|e| url_error(e, host))
        }
        Err(e) => Err(url_error(e, host)),
    }
}

// ------------------------------------------------------------------------------------------------------- errors
fn rustls_error(e: &ureq::Error) -> Option<&rustls::Error> {
    match e {
        ureq::Error::Rustls(r) => Some(r),
        ureq::Error::Io(e) => e.get_ref()?.downcast_ref(),
        _ => None,
    }
}
fn certificate_error(e: &ureq::Error) -> Option<&Bad> {
    match rustls_error(e)? {
        rustls::Error::InvalidCertificate(c) => Some(c),
        _ => None,
    }
}
/// The URLError Python raises, with OpenSSL's words for a certificate that is refused.
fn url_error(e: ureq::Error, host: &str) -> Error {
    let reason = if let Some(c) = certificate_error(&e) {
        let why = match c {
            Bad::Expired | Bad::ExpiredContext { .. } => "certificate has expired".into(),
            Bad::NotValidYet | Bad::NotValidYetContext { .. } => "certificate is not yet valid".into(),
            Bad::UnknownIssuer => "unable to get local issuer certificate".into(),
            Bad::NotValidForName | Bad::NotValidForNameContext { .. } => {
                format!("Hostname mismatch, certificate is not valid for '{host}'.")
            }
            c => c.to_string(),
        };
        format!("[SSL: CERTIFICATE_VERIFY_FAILED] certificate verify failed: {why}")
    } else {
        match &e {
            ureq::Error::Timeout(ureq::Timeout::PerRead | ureq::Timeout::PerWrite) => {
                return Error::new("TimeoutError", "The read operation timed out");
            }
            ureq::Error::Timeout(_) => "timed out".into(),
            ureq::Error::HostNotFound => lookup_error("Name or service not known"),
            ureq::Error::ConnectProxyFailed(t) => format!("Tunnel connection failed: {t}"),
            ureq::Error::Io(e) => match e.to_string().strip_prefix("failed to lookup address information: ") {
                Some(t) => lookup_error(t),
                None if e.raw_os_error().is_some_and(|n| WINDOWS && (11001..=11004).contains(&n)) => {
                    format!("[Errno {}] getaddrinfo failed", e.raw_os_error().unwrap_or(0))
                }
                None => error_text(e, None),
            },
            e => e.to_string(),
        }
    };
    Error::new("URLError", format!("<urlopen error {reason}>"))
}
fn lookup_error(t: &str) -> String {
    match t {
        "Name or service not known" => format!("[Errno -2] {t}"),
        "Temporary failure in name resolution" => format!("[Errno -3] {t}"),
        "No address associated with hostname" => format!("[Errno -5] {t}"),
        _ => t.into(),
    }
}
/// The body, with a timeout worded as Python's.
struct Body<R: Read>(R);
impl<R: Read> Read for Body<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b).map_err(|e| {
            let late = e.kind() == io::ErrorKind::TimedOut
                || e.get_ref().is_some_and(|x| x.downcast_ref().is_some_and(|x| matches!(x, ureq::Error::Timeout(_))));
            if late { io::Error::new(io::ErrorKind::TimedOut, "The read operation timed out") } else { e }
        })
    }
}

// ------------------------------------------------------------------------------------------------------- addresses
/// urllib.parse.urljoin for a Location header, with what is no plain ASCII percent-encoded as urllib does.
fn urljoin(base: &str, to: &[u8]) -> String {
    let mut t = String::new();
    for b in to {
        if (0x21..0x7F).contains(b) { t.push(*b as char) } else { t += &format!("%{b:02X}") }
    }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let path_at = base[scheme_end..].find(['/', '?', '#']).map_or(base.len(), |i| i + scheme_end);
    let (origin, path) = base.split_at(path_at);
    let has_scheme = t.split_once(':').is_some_and(|(s, _)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    if has_scheme {
        t
    } else if t.starts_with("//") {
        format!("{}{t}", &base[..scheme_end.saturating_sub(2)])
    } else if t.starts_with('/') {
        origin.to_string() + &t
    } else {
        let path = path.split(['?', '#']).next().unwrap_or("");
        if t.starts_with('?') {
            return format!("{origin}{path}{t}");
        }
        let (p, q) = t.split_at(t.find(['?', '#']).unwrap_or(t.len()));
        let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
        let mut full = posix::normpath(&format!("/{dir}{p}")).trim_start_matches('/').to_string();
        if p.is_empty() || p.ends_with('/') {
            full.push('/');
        }
        format!("{origin}/{full}{q}")
    }
}

// ----------------------------------------------------------------------------------------------------------- proxy
/// The proxy for one request, as urllib picks it: <scheme>_proxy (the lower-case name first; empty, it turns the
/// upper-case one off) unless no_proxy names the host; with no *_proxy variable at all, on Windows the system's
/// setting (`system`: the server and the hosts it is not for).
fn proxy_for(scheme: &str, host: &str, env: &Env, system: &dyn Fn() -> Option<(String, String)>) -> Option<String> {
    let var = |name: &str| {
        let v = env.get(&format!("{name}_proxy")).or_else(|| env.get(&format!("{}_PROXY", name.to_uppercase())));
        v.filter(|v| !v.is_empty())
    };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_lowercase();
    if env.0.iter().any(|(k, v)| k.to_lowercase().ends_with("_proxy") && !v.is_empty()) {
        let no = var("no").unwrap_or("");
        let skip = no == "*"
            || no.split(',').any(|n| {
                let n = n.trim().trim_start_matches('.').to_lowercase();
                !n.is_empty() && (host == n || host.ends_with(&format!(".{n}")))
            });
        return var(scheme).filter(|_| !skip).map(String::from);
    }
    let (server, over) = system()?;
    let skip = over.split(';').any(|t| match t.trim() {
        "<local>" => !host.contains('.'),
        t => glob(&t.to_lowercase(), &host),
    });
    if skip {
        return None;
    }
    let all = !server.contains(['=', ';']);
    let p = if all {
        server.as_str()
    } else {
        server.split(';').find_map(|p| p.split_once('=').filter(|(s, _)| *s == scheme).map(|(_, a)| a))?
    };
    (!p.is_empty()).then(|| if p.contains("://") { p.into() } else { format!("http://{p}") })
}
/// fnmatch with * and ?
fn glob(pat: &str, s: &str) -> bool {
    match pat.chars().next() {
        None => s.is_empty(),
        Some('*') => {
            (0..=s.len()).filter(|i| s.is_char_boundary(*i)).any(|i| glob(pat.trim_start_matches('*'), &s[i..]))
        }
        Some(c) => {
            s.chars().next().is_some_and(|d| (c == '?' || c == d) && glob(&pat[c.len_utf8()..], &s[d.len_utf8()..]))
        }
    }
}
#[cfg(unix)]
fn system_proxy() -> Option<(String, String)> {
    None
}
/// The proxy set in Windows' Internet options, and its exceptions.
#[cfg(windows)]
fn system_proxy() -> Option<(String, String)> {
    use crate::win;
    const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
    if win::reg_dword(win::HKCU, KEY, "ProxyEnable")? == 0 {
        return None;
    }
    let text = |n: &str| win::reg_text(win::HKCU, KEY, n, 0);
    Some((text("ProxyServer")?, text("ProxyOverride").unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, Command, Stdio};

    #[test]
    fn redirects_are_joined() {
        for (base, to, want) in [
            ("https://a.b/c/d?x=1", "https://e.f/g", "https://e.f/g"),
            ("https://a.b/c/d?x=1", "/g?y", "https://a.b/g?y"),
            ("https://a.b/c/d?x=1", "g", "https://a.b/c/g"),
            ("https://a.b/c/d", "../g/", "https://a.b/g/"),
            ("https://a.b", "g", "https://a.b/g"),
            ("https://a.b/c", "//e.f/g h", "https://e.f/g%20h"),
            ("https://a.b/c?x", "?y=http://z", "https://a.b/c?y=http://z"),
            ("https://a.b/c", "ftp://z", "ftp://z"),
        ] {
            assert_eq!(urljoin(base, to.as_bytes()), want);
        }
    }
    #[test]
    fn proxies_as_urllib() {
        let none = || None;
        let env = |l: &[(&str, &str)]| {
            let mut e = Env::default();
            l.iter().for_each(|(k, v)| e.set(k, *v));
            e
        };
        let p = |e: &Env, h: &str| proxy_for("https", h, e, &none);
        let e = env(&[("HTTPS_PROXY", "http://p:1"), ("no_proxy", "localhost, .corp.example,10.0.0.1")]);
        assert_eq!(p(&e, "github.com").as_deref(), Some("http://p:1"));
        for h in ["localhost", "corp.example", "a.CORP.example", "10.0.0.1"] {
            assert_eq!(p(&e, h), None, "{h}");
        }
        assert!(p(&e, "xcorp.example").is_some());
        assert_eq!(proxy_for("http", "x.org", &e, &none), None);
        assert_eq!(p(&env(&[("HTTPS_PROXY", "http://p:1"), ("NO_PROXY", "*")]), "x.org"), None);
        assert_eq!(p(&env(&[("ALL_PROXY", "http://p:1")]), "x.org"), None);
        if !WINDOWS {
            assert_eq!(p(&env(&[("HTTPS_PROXY", "http://p:1"), ("https_proxy", "")]), "x.org"), None);
            assert_eq!(
                p(&env(&[("HTTPS_PROXY", "http://a"), ("https_proxy", "http://b")]), "x.org").unwrap(),
                "http://b"
            );
        }
        // Windows' own setting, only without a *_proxy variable
        let sys = || Some(("p:8080".to_string(), "<local>;*.corp.example;10.?.0.1".to_string()));
        let s = |e: &Env, h: &str| proxy_for("https", h, e, &sys);
        assert_eq!(s(&Env::default(), "x.org").as_deref(), Some("http://p:8080"));
        for h in ["intranet", "a.corp.example", "10.2.0.1"] {
            assert_eq!(s(&Env::default(), h), None, "{h}");
        }
        assert_eq!(s(&env(&[("no_proxy", "z")]), "x.org"), None);
        let each = || Some(("http=a:1;https=b:2".to_string(), String::new()));
        assert_eq!(proxy_for("https", "x.org", &Env::default(), &each).as_deref(), Some("http://b:2"));
    }

    // The chain github.com has had since 2026-12-26 (leaf <- YE2 <- Root YE <- ISRG Root X2 <- ISRG Root X1), made
    // here with the openssl program and served by it, as tools/tests/test_https_open.py does.
    const EXT: &str = "[ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n\
        subjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid\n[leaf]\nbasicConstraints=critical,CA:FALSE\n\
        keyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost\n\
        subjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid\n";
    const CA_CNF: &str = "[ca]\ndefault_ca=dates\n[dates]\ndatabase=index.txt\nnew_certs_dir=.\nrand_serial=yes\n\
        default_md=sha256\npolicy=names\n[names]\ncommonName=supplied\n";
    struct Server(Child, String);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
            rmtree(&self.1);
        }
    }
    fn openssl(d: &str, args: &[&str]) {
        let o = Command::new("openssl").args(args).current_dir(d).output().unwrap();
        assert!(o.status.success(), "openssl {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }
    /// name.pem for the key of subject, signed by issuer; expired: with the dates of the copy in Windows' CA store.
    fn cert(d: &str, name: &str, subject: &str, issuer: Option<&str>, expired: bool, section: &str) {
        let key = format!("{}.key", subject.replace(' ', ""));
        if !isfile(&join2(d, &key)) {
            openssl(d, &["genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", &key]);
        }
        let (subj, pem) = (format!("/CN={subject}"), format!("{name}.pem"));
        openssl(d, &["req", "-new", "-config", "req.cnf", "-key", &key, "-subj", &subj, "-out", "csr"]);
        let (ca, cakey) = (format!("{}.pem", issuer.unwrap_or("")), format!("{}.key", issuer.unwrap_or("")));
        let tail = ["-extfile", "ext.cnf", "-extensions", section, "-out", &pem];
        if expired {
            let a = ["ca", "-batch", "-notext", "-config", "ca.cnf", "-in", "csr", "-cert", &ca, "-keyfile", &cakey];
            let dates = ["-startdate", "20200904000000Z", "-enddate", "20250915160000Z"];
            return openssl(d, &[&a[..], &dates, &tail].concat());
        }
        let serial = listdir(d).unwrap().len().to_string();
        let by = if issuer.is_some() { vec!["-CA", &ca, "-CAkey", &cakey] } else { vec!["-signkey", &key] };
        let a = ["x509", "-req", "-in", "csr", "-set_serial", &serial, "-days", "30"];
        openssl(d, &[&a[..], &by, &tail].concat())
    }
    fn server(d: &str) -> (Server, String) {
        let mut c = Command::new("openssl")
            .args(["s_server", "-accept", "127.0.0.1:0", "-cert", "leaf.pem", "-key", "localhost.key"])
            .args(["-cert_chain", "chain.pem", "-HTTP"])
            .current_dir(d)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut port = String::new();
        let mut out = BufReader::new(c.stdout.take().unwrap());
        let mut line = String::new();
        while port.is_empty() && out.read_line(&mut line).unwrap() > 0 {
            port = line.trim().strip_prefix("ACCEPT ").and_then(|a| a.rsplit_once(':')).map_or("", |a| a.1).into();
            line.clear();
        }
        std::thread::spawn(move || io::copy(&mut out, &mut io::sink()));
        (Server(c, d.into()), port)
    }
    #[test]
    fn certificates() {
        if crate::proc::which("openssl").is_none() {
            eprintln!("skipped: needs the openssl program");
            return;
        }
        let d = join2(&std::env::temp_dir().to_string_lossy(), &format!("vekta-https-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let put = |n: &str, t: &str| std::fs::File::create(join2(&d, n)).unwrap().write_all(t.as_bytes()).unwrap();
        put("ext.cnf", EXT);
        put("ca.cnf", CA_CNF);
        put("index.txt", "");
        put("req.cnf", "[req]\ndistinguished_name=dn\n[dn]\n");
        put("body.txt", "HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nhello");
        put("gone.txt", "HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        put("moved.txt", "HTTP/1.0 302 Found\r\nLocation: body.txt\r\nContent-Length: 0\r\n\r\n");
        put("ring.txt", "HTTP/1.0 302 Found\r\nLocation: ring.txt\r\nContent-Length: 0\r\n\r\n");
        cert(&d, "RootX1", "Root X1", None, false, "ca");
        cert(&d, "RootX2", "Root X2", None, false, "ca");
        cert(&d, "X2-old", "Root X2", Some("RootX1"), true, "ca");
        cert(&d, "X2-new", "Root X2", Some("RootX1"), false, "ca");
        cert(&d, "RootYE", "Root YE", Some("RootX2"), false, "ca");
        cert(&d, "YE2", "YE2", Some("RootYE"), false, "ca");
        cert(&d, "leaf", "localhost", Some("YE2"), false, "leaf");
        cert(&d, "Other", "Other Root", None, false, "ca");
        let pem = |n: &str| std::fs::read_to_string(join2(&d, &format!("{n}.pem"))).unwrap();
        put("chain.pem", &(pem("YE2") + &pem("RootYE") + &pem("X2-new")));
        let root = |n: &str| Certificate::from_pem(pem(n).as_bytes()).unwrap().to_owned();
        let (_server, port) = server(&d);
        let get = |host: &str, file: &str, names: &[&str]| {
            let url = format!("https://{host}:{port}/{file}");
            let certs = || names.iter().map(|n| root(n)).collect();
            open(false, &url, &[("User-Agent", "t")], Duration::from_secs(10), &|_, _| None, &certs)
        };
        // the bug: the expired copy of Root X2 among the roots
        for roots in [&["RootX1"][..], &["X2-old", "RootX1"], &["RootX1", "X2-old"], &["X2-old"]] {
            let mut r = get("localhost", "body.txt", roots).unwrap();
            let mut t = String::new();
            r.body.read_to_string(&mut t).unwrap();
            assert_eq!((r.status, r.length, t.as_str()), (200, Some(5), "hello"), "{roots:?}");
        }
        let refused = |host: &str, roots: &[&str]| get(host, "body.txt", roots).unwrap_err();
        let e = refused("localhost", &["Other"]);
        assert_eq!(e.name, "URLError");
        assert!(e.text.ends_with("certificate verify failed: unable to get local issuer certificate>"), "{e}");
        assert!(refused("localhost", &[]).text.contains("unable to get local issuer"));
        assert!(refused("127.0.0.1", &["RootX1"]).text.contains("Hostname mismatch"));
        let e = get("localhost", "gone.txt", &["RootX1"]).unwrap_err();
        assert_eq!((e.name, e.text.as_str()), ("HTTPError", "HTTP Error 404: Not Found"));
        assert_eq!(get("localhost", "moved.txt", &["RootX1"]).unwrap().length, Some(5));
        assert_eq!(get("localhost", "ring.txt", &["RootX1"]).unwrap_err().name, "HTTPError");
        drop(_server);
        let e = get("localhost", "body.txt", &["RootX1"]).unwrap_err();
        assert!(e.text.contains("refused"), "{e}");
    }
}
