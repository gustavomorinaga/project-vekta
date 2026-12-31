//! tools/release/https_open.py: HTTPS with the system's roots
use crate::py::*;

pub struct Response {
    pub status: u16,
    /// Content-Length, when the server said it.
    pub length: Option<u64>,
    pub body: Box<dyn std::io::Read>,
}
/// urlopen: redirects followed, a status of 400 or more is an error (HTTPError, "HTTP Error 404: Not Found").
/// timeout: for the connection and for each read, as a socket timeout.
pub fn urlopen(url: &str, headers: &[(&str, &str)], timeout: std::time::Duration) -> Res<Response> {
    todo!()
}
