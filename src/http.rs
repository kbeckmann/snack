//! A minimal HTTP/1.1 client for image previews: HEAD and GET over plain
//! TCP or TLS (rustls with the webpki roots, as the XMPP connection uses),
//! redirects, chunked and length-delimited bodies, size limits and timeouts.
//! Connections are not reused.

use std::sync::{ Arc, OnceLock };
use std::time::Duration;

use tokio::io::{ AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader };
use tokio::net::TcpStream;
use tokio_rustls::rustls::{ ClientConfig, RootCertStore, pki_types::ServerName };

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_REDIRECTS: usize = 5;
const MAX_HEAD: usize = 64 * 1024;
const USER_AGENT: &str = concat!("Snack/", env!("CARGO_PKG_VERSION"));

/// A parsed http or https URL.
#[derive(Debug, Clone, PartialEq)]
pub struct Url { pub tls: bool, pub host: String, pub port: u16, pub path: String }

impl Url {
    pub fn parse(url: &str) -> Result<Self, String> {
        let (tls, rest) = if let Some(rest) = strip_prefix_ignore_case(url, "https://") { (true, rest) }
            else if let Some(rest) = strip_prefix_ignore_case(url, "http://") { (false, rest) }
            else { return Err("not an http or https link".into()) };
        let rest = rest.split('#').next().unwrap_or("");
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        if authority.contains('@') { return Err("links with credentials are not fetched".into()); }
        let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
            let (host, after) = bracketed.split_once(']').ok_or("bad IPv6 address")?;
            (host.to_string(), after.strip_prefix(':'))
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) => (host.to_string(), Some(port)),
                None => (authority.to_string(), None),
            }
        };
        let port = match port {
            Some(port) => port.parse().map_err(|_| "bad port")?,
            None => if tls { 443 } else { 80 },
        };
        // Internationalized names would need IDNA; such links get no preview.
        if host.is_empty() || !host.is_ascii() || host.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) {
            return Err("unsupported host".into());
        }
        let path = if path.is_empty() { "/".to_string() }
            else if path.starts_with('?') { format!("/{path}") } else { path.to_string() };
        if path.bytes().any(|b| b <= b' ' || b == 0x7f) { return Err("bad path".into()); }
        Ok(Self { tls, host: host.to_ascii_lowercase(), port, path })
    }

    /// The Host header value.
    fn authority(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == if self.tls { 443 } else { 80 } { host } else { format!("{host}:{}", self.port) }
    }

    /// Resolves a Location header against this URL.
    fn join(&self, location: &str) -> Result<Self, String> {
        if location.contains("://") { return Self::parse(location); }
        let scheme = if self.tls { "https" } else { "http" };
        if let Some(rest) = location.strip_prefix("//") { return Self::parse(&format!("{scheme}://{rest}")); }
        let path = if location.starts_with('/') { location.to_string() } else {
            let base = self.path.split('?').next().unwrap_or("/");
            format!("{}{location}", &base[..base.rfind('/').map_or(0, |i| i + 1)])
        };
        Self::parse(&format!("{scheme}://{}{path}", self.authority()))
    }
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len()).filter(|head| head.eq_ignore_ascii_case(prefix)).map(|_| &text[prefix.len()..])
}

/// A response's status line and headers.
#[derive(Debug, Clone)]
pub struct Head { pub status: u16, headers: Vec<(String, String)> }

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
    pub fn content_length(&self) -> Option<u64> { self.header("content-length")?.trim().parse().ok() }
    pub fn success(&self) -> bool { (200..300).contains(&self.status) }

    fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let mut parts = status_line.splitn(3, ' ');
        if !parts.next().is_some_and(|version| version.starts_with("HTTP/1.")) { return Err("not an HTTP/1 response".into()); }
        let status = parts.next().and_then(|code| code.parse().ok()).ok_or("bad status line")?;
        let headers = lines.filter(|line| !line.is_empty()).filter_map(|line| line.split_once(':'))
            .map(|(key, value)| (key.trim().to_string(), value.trim().to_string())).collect();
        Ok(Self { status, headers })
    }
}

trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

fn tls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        Arc::new(ClientConfig::builder().with_root_certificates(roots).with_no_client_auth())
    }).clone()
}

async fn connect(url: &Url) -> Result<Box<dyn Stream>, String> {
    let host = url.host.clone();
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), url.port))).await
        .map_err(|_| "connection timed out".to_string())?.map_err(|error| error.to_string())?;
    if !url.tls { return Ok(Box::new(tcp)); }
    let name = ServerName::try_from(host).map_err(|error| error.to_string())?;
    let tls = tokio_rustls::TlsConnector::from(tls_config()).connect(name, tcp).await.map_err(|error| error.to_string())?;
    Ok(Box::new(tls))
}

/// Sends one request and reads the head. The body is left on the reader.
async fn send(method: &str, url: &Url) -> Result<(Head, BufReader<Box<dyn Stream>>), String> {
    let mut stream = connect(url).await?;
    let request = format!("{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {USER_AGENT}\r\nAccept: */*\r\n\
        Accept-Encoding: identity\r\nConnection: close\r\n\r\n", url.path, url.authority());
    stream.write_all(request.as_bytes()).await.map_err(|error| error.to_string())?;
    stream.flush().await.map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    loop {
        let read = reader.read_until(b'\n', &mut head).await.map_err(|error| error.to_string())?;
        if read == 0 { return Err("connection closed before the response".into()); }
        if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") { break; }
        if head.len() > MAX_HEAD { return Err("response headers too large".into()); }
    }
    let text = String::from_utf8_lossy(&head).replace("\r\n", "\n").replace('\n', "\r\n");
    Ok((Head::parse(&text)?, reader))
}

/// Follows redirects and returns the final head with its body reader.
async fn open(method: &str, url: &str) -> Result<(Head, BufReader<Box<dyn Stream>>), String> {
    let mut url = Url::parse(url)?;
    for _ in 0..=MAX_REDIRECTS {
        let (head, reader) = send(method, &url).await?;
        if matches!(head.status, 301 | 302 | 303 | 307 | 308) && let Some(location) = head.header("location") {
            url = url.join(location)?;
            continue;
        }
        return Ok((head, reader));
    }
    Err("too many redirects".into())
}

/// The head of a HEAD request.
pub async fn head(url: &str) -> Result<Head, String> {
    tokio::time::timeout(TIMEOUT, async { open("HEAD", url).await.map(|(head, _)| head) }).await
        .map_err(|_| "request timed out".to_string())?
}

/// A GET request. `accept` sees the head first; the body is only read when
/// it returns true, and only up to `limit` bytes (`None` beyond it).
pub async fn get(url: &str, limit: u64, accept: impl FnOnce(&Head) -> bool) -> Result<(Head, Option<Vec<u8>>), String> {
    tokio::time::timeout(TIMEOUT, async {
        let (head, mut reader) = open("GET", url).await?;
        if !head.success() || !accept(&head) || head.content_length().is_some_and(|length| length > limit) {
            return Ok((head, None));
        }
        let chunked = head.header("transfer-encoding").is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
        let body = if chunked { read_chunked(&mut reader, limit).await? } else {
            read_limited(&mut reader, head.content_length(), limit).await?
        };
        Ok((head, body))
    }).await.map_err(|_| "request timed out".to_string())?
}

async fn read_limited(reader: &mut (impl AsyncRead + Unpin), length: Option<u64>, limit: u64) -> Result<Option<Vec<u8>>, String> {
    let mut body = Vec::new();
    let wanted = length.unwrap_or(limit + 1);
    reader.take(wanted.min(limit + 1)).read_to_end(&mut body).await.map_err(|error| error.to_string())?;
    if body.len() as u64 > limit { return Ok(None); }
    if length.is_some_and(|length| (body.len() as u64) < length) { return Err("response body ended early".into()); }
    Ok(Some(body))
}

async fn read_chunked(reader: &mut (impl AsyncBufRead + Unpin), limit: u64) -> Result<Option<Vec<u8>>, String> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await.map_err(|error| error.to_string())?;
        let size = u64::from_str_radix(line.trim().split(';').next().unwrap_or("").trim(), 16).map_err(|_| "bad chunk size")?;
        if size == 0 { return Ok(Some(body)); }
        if body.len() as u64 + size > limit { return Ok(None); }
        let start = body.len();
        body.resize(start + size as usize, 0);
        reader.read_exact(&mut body[start..]).await.map_err(|error| error.to_string())?;
        let mut end = [0; 2];
        reader.read_exact(&mut end).await.map_err(|error| error.to_string())?;
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_parse_and_join() {
        let url = Url::parse("HTTPS://Example.org/a/b.png?x=1#frag").unwrap();
        assert_eq!(url, Url { tls: true, host: "example.org".into(), port: 443, path: "/a/b.png?x=1".into() });
        assert_eq!(Url::parse("http://[::1]:8080").unwrap(), Url { tls: false, host: "::1".into(), port: 8080, path: "/".into() });
        assert_eq!(Url::parse("http://h?q").unwrap().path, "/?q");
        assert!(Url::parse("ftp://h/").is_err() && Url::parse("http://u:p@h/").is_err() && Url::parse("http://bücher.de/").is_err());
        assert_eq!(url.join("c.png").unwrap().path, "/a/c.png");
        assert_eq!(url.join("/c.png").unwrap().path, "/c.png");
        assert_eq!(url.join("//cdn.example/x").unwrap().host, "cdn.example");
        assert_eq!(url.join("http://other:81/y").unwrap(), Url { tls: false, host: "other".into(), port: 81, path: "/y".into() });
    }

    // Serves canned responses, one per connection, in order.
    async fn serve(responses: Vec<Vec<u8>>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept().await else { return; };
                let mut buf = vec![0; 4096];
                let _ = socket.read(&mut buf).await;
                let _ = socket.write_all(&response).await;
            }
        });
        addr
    }

    #[tokio::test]
    async fn redirects_chunks_and_limits() {
        let addr = serve(vec![
            b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n3;x=y\r\nefg\r\n0\r\n\r\n".to_vec(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789".to_vec(),
            b"HTTP/1.1 200 OK\r\n\r\nuntil the end".to_vec(),
        ]).await;
        let (head, body) = get(&format!("http://{addr}/start"), 100, |head| head.header("CONTENT-TYPE") == Some("image/png")).await.unwrap();
        assert_eq!((head.status, body.as_deref()), (200, Some(&b"abcdefg"[..])));
        let (_, body) = get(&format!("http://{addr}/"), 5, |_| true).await.unwrap();
        assert_eq!(body, None);
        let (_, body) = get(&format!("http://{addr}/"), 100, |_| true).await.unwrap();
        assert_eq!(body.as_deref(), Some(&b"until the end"[..]));
    }

    // Needs the network: cargo test live_https -- --ignored
    #[tokio::test]
    #[ignore]
    async fn live_https() {
        let head = head("https://www.rust-lang.org/static/images/rust-logo-blk.svg").await.unwrap();
        assert!(head.success(), "{head:?}");
        let (head, body) = get("https://www.rust-lang.org/static/images/rust-logo-blk.svg", 1 << 20, |_| true).await.unwrap();
        assert!(head.success() && body.is_some_and(|body| body.starts_with(b"<svg") || body.starts_with(b"<?xml")));
    }
}
