//! Minimal reference registry for `lopm`.
//!
//! Implements the HTTP layout in SPEC-09:
//!
//! - `GET  /packages/{name}/{version}` → signed `.tar.gz` package
//! - `PUT  /packages/{name}/{version}` → publish (optional bearer token)
//! - `GET  /index.json` → package index
//!
//! Packages are stored as plain files under `<root>/packages/<name>/<version>`;
//! an optional `<version>.sig` sidecar is returned as `X-LOPM-Signature`.
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_BODY: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct RegistryConfig {
    pub root: PathBuf,
    /// When set, PUT requests must send `Authorization: Bearer <token>`.
    pub token: Option<String>,
}

impl RegistryConfig {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            token: None,
        }
    }

    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }
}

pub struct Registry {
    listener: TcpListener,
    config: Arc<RegistryConfig>,
}

impl Registry {
    pub fn bind(addr: &str, config: RegistryConfig) -> io::Result<Self> {
        Ok(Self {
            listener: TcpListener::bind(addr)?,
            config: Arc::new(config),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Serve until the process exits.
    pub fn run(self) -> io::Result<()> {
        for stream in self.listener.incoming() {
            let stream = match stream {
                Ok(stream) => stream,
                Err(error) => {
                    eprintln!("loregistry: accept failed: {error}");
                    continue;
                }
            };
            let config = Arc::clone(&self.config);
            std::thread::spawn(move || {
                if let Err(error) = handle_connection(stream, &config) {
                    eprintln!("loregistry: connection failed: {error}");
                }
            });
        }
        Ok(())
    }
}

struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

enum ReadError {
    Io(io::Error),
    TooLarge,
    LengthRequired,
    Malformed(&'static str),
}

impl From<io::Error> for ReadError {
    fn from(error: io::Error) -> Self {
        ReadError::Io(error)
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn read_request(stream: &mut TcpStream) -> Result<Option<Request>, ReadError> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(None);
    }
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or(ReadError::Malformed("missing method"))?
        .to_string();
    let target = parts
        .next()
        .ok_or(ReadError::Malformed("missing target"))?
        .to_string();

    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            return Err(ReadError::Malformed("invalid header"));
        };
        headers.push((key.trim().to_ascii_lowercase(), value.trim().to_string()));
    }

    let content_length = match header(&headers, "content-length") {
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| ReadError::Malformed("invalid Content-Length"))?,
        None if method == "PUT" => return Err(ReadError::LengthRequired),
        None => 0,
    };
    if content_length > MAX_BODY {
        return Err(ReadError::TooLarge);
    }
    let mut body = vec![0u8; content_length as usize];
    reader.read_exact(&mut body)?;

    Ok(Some(Request {
        method,
        target,
        headers,
        body,
    }))
}

fn handle_connection(mut stream: TcpStream, config: &RegistryConfig) -> io::Result<()> {
    let request = match read_request(&mut stream) {
        Ok(Some(request)) => request,
        Ok(None) => return Ok(()),
        Err(ReadError::TooLarge) => {
            return respond(&mut stream, 413, "Payload Too Large", &[], b"body too large\n")
        }
        Err(ReadError::LengthRequired) => {
            return respond(
                &mut stream,
                411,
                "Length Required",
                &[],
                b"Content-Length required\n",
            )
        }
        Err(ReadError::Malformed(message)) => {
            return respond(&mut stream, 400, "Bad Request", &[], message.as_bytes())
        }
        Err(ReadError::Io(error)) => return Err(error),
    };

    let response = handle_request(&request, config);
    respond(
        &mut stream,
        response.status,
        response.reason,
        &response.headers,
        &response.body,
    )
}

struct Response {
    status: u16,
    reason: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

fn text_response(status: u16, reason: &'static str, text: &str) -> Response {
    Response {
        status,
        reason,
        headers: vec![("Content-Type", "text/plain; charset=utf-8".into())],
        body: text.as_bytes().to_vec(),
    }
}

fn handle_request(request: &Request, config: &RegistryConfig) -> Response {
    if request.target == "/" {
        return match request.method.as_str() {
            "GET" => text_response(
                200,
                "OK",
                "loregistry - Lingua Omnibus package registry\n\
                 GET /index.json\n\
                 GET /packages/{name}/{version}\n\
                 PUT /packages/{name}/{version}\n",
            ),
            _ => text_response(405, "Method Not Allowed", "method not allowed\n"),
        };
    }
    if request.target == "/index.json" {
        return match request.method.as_str() {
            "GET" => Response {
                status: 200,
                reason: "OK",
                headers: vec![("Content-Type", "application/json".into())],
                body: index_json(&config.root).into_bytes(),
            },
            _ => text_response(405, "Method Not Allowed", "method not allowed\n"),
        };
    }
    let Some((name, version)) = parse_package_path(&request.target) else {
        return text_response(404, "Not Found", "not found\n");
    };
    match request.method.as_str() {
        "GET" => get_package(config, name, version),
        "PUT" => put_package(config, request, name, version),
        _ => text_response(405, "Method Not Allowed", "method not allowed\n"),
    }
}

fn get_package(config: &RegistryConfig, name: &str, version: &str) -> Response {
    let dir = config.root.join("packages").join(name);
    let version = if version == "latest" {
        match latest_version(&dir) {
            Some(version) => version,
            None => return text_response(404, "Not Found", "no published versions\n"),
        }
    } else {
        version.to_string()
    };
    let path = dir.join(&version);
    let Ok(body) = fs::read(&path) else {
        return text_response(404, "Not Found", "package not found\n");
    };
    let mut headers = vec![("Content-Type", "application/tar+gzip".to_string())];
    let signature_path = path.with_file_name(format!("{version}.sig"));
    if let Ok(signature) = fs::read_to_string(&signature_path) {
        let signature = signature.trim();
        if !signature.is_empty() {
            headers.push(("X-LOPM-Signature", signature.to_string()));
        }
    }
    Response {
        status: 200,
        reason: "OK",
        headers,
        body,
    }
}

fn put_package(
    config: &RegistryConfig,
    request: &Request,
    name: &str,
    version: &str,
) -> Response {
    if version == "latest" {
        return text_response(400, "Bad Request", "cannot publish to 'latest'\n");
    }
    if let Some(token) = &config.token {
        let expected = format!("Bearer {token}");
        if !constant_time_eq(header(&request.headers, "authorization").unwrap_or_default(), &expected) {
            return text_response(401, "Unauthorized", "missing or invalid bearer token\n");
        }
    }
    let dir = config.root.join("packages").join(name);
    if let Err(error) = fs::create_dir_all(&dir) {
        return text_response(500, "Internal Server Error", &format!("cannot create {dir:?}: {error}\n"));
    }
    let path = dir.join(version);
    let tmp = dir.join(format!(".{version}.tmp"));
    if let Err(error) = fs::write(&tmp, &request.body).and_then(|_| fs::rename(&tmp, &path)) {
        let _ = fs::remove_file(&tmp);
        return text_response(500, "Internal Server Error", &format!("cannot store package: {error}\n"));
    }
    let signature_path = path.with_file_name(format!("{version}.sig"));
    match header(&request.headers, "x-lopm-signature") {
        Some(signature) => {
            if let Err(error) = fs::write(&signature_path, signature) {
                return text_response(500, "Internal Server Error", &format!("cannot store signature: {error}\n"));
            }
        }
        None => {
            let _ = fs::remove_file(&signature_path);
        }
    }
    text_response(201, "Created", "published\n")
}

fn parse_package_path(target: &str) -> Option<(&str, &str)> {
    let rest = target.strip_prefix("/packages/")?;
    let mut parts = rest.split('/');
    let name = parts.next()?;
    let version = parts.next()?;
    if parts.next().is_some() || !valid_segment(name) || !valid_segment(version) {
        return None;
    }
    Some((name, version))
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment.len() <= 128
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

fn latest_version(dir: &Path) -> Option<String> {
    let mut versions: Vec<String> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_file() && valid_segment(&name) && !name.ends_with(".sig") {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    versions.sort_by(|a, b| compare_versions(a, b));
    versions.pop()
}

/// Constant-time string comparison to prevent timing attacks on bearer tokens.
/// Returns true if `a` and `b` are equal, false otherwise. The comparison time
/// is independent of the contents (only depends on length).
fn constant_time_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut result = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        result |= x ^ y;
    }
    result == 0
}

fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(version: &str) -> (Vec<u64>, String) {
        let core = version.split(['-', '+']).next().unwrap_or(version);
        let numbers = core
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect();
        let prerelease = version.splitn(2, '-').nth(1).unwrap_or("").to_string();
        (numbers, prerelease)
    }
    let (a_numbers, a_pre) = key(a);
    let (b_numbers, b_pre) = key(b);
    a_numbers.cmp(&b_numbers).then_with(|| match (a_pre.is_empty(), b_pre.is_empty()) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        (false, false) => a_pre.cmp(&b_pre),
    })
}

pub fn index_json(root: &Path) -> String {
    let mut packages: Vec<String> = Vec::new();
    let mut names: Vec<PathBuf> = fs::read_dir(root.join("packages"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    for dir in names {
        let Some(name) = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| valid_segment(name))
        else {
            continue;
        };
        let mut versions: Vec<String> = fs::read_dir(&dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| {
                        let version = entry.file_name().to_string_lossy().into_owned();
                        if entry.path().is_file()
                            && valid_segment(&version)
                            && !version.ends_with(".sig")
                        {
                            Some(version)
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        versions.sort_by(|a, b| compare_versions(a, b));
        if versions.is_empty() {
            continue;
        }
        let versions = versions
            .iter()
            .map(|version| format!("\"{version}\""))
            .collect::<Vec<_>>()
            .join(",");
        packages.push(format!("{{\"name\":\"{name}\",\"versions\":[{versions}]}}"));
    }
    format!("{{\"packages\":[{}]}}\n", packages.join(","))
}

fn respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    head.push_str("Connection: close\r\n");
    for (key, value) in headers {
        head.push_str(&format!("{key}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "loregistry-test-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn start(config: RegistryConfig) -> (String, PathBuf) {
        let root = config.root.clone();
        let registry = Registry::bind("127.0.0.1:0", config).unwrap();
        let addr = registry.local_addr().unwrap();
        std::thread::spawn(move || {
            let _ = registry.run();
        });
        (format!("http://{addr}"), root)
    }

    #[test]
    fn parses_package_paths() {
        assert_eq!(parse_package_path("/packages/pons/0.1.0"), Some(("pons", "0.1.0")));
        assert_eq!(parse_package_path("/packages/pons/0.1.0/extra"), None);
        assert_eq!(parse_package_path("/packages/../etc/passwd"), None);
        assert_eq!(parse_package_path("/packages/pons/"), None);
        assert_eq!(parse_package_path("/other/pons/0.1.0"), None);
    }

    #[test]
    fn compares_versions_numerically() {
        assert_eq!(compare_versions("0.9.0", "0.10.0"), std::cmp::Ordering::Less);
        assert_eq!(compare_versions("1.0.0", "1.0.0-rc1"), std::cmp::Ordering::Greater);
        assert_eq!(compare_versions("1.0.0-rc1", "1.0.0-rc2"), std::cmp::Ordering::Less);
    }

    #[test]
    fn publishes_and_serves_a_package() {
        let root = temp_root();
        let (url, _) = start(RegistryConfig::new(&root));
        let body = b"package-bytes";
        let response = ureq::put(&format!("{url}/packages/pons/0.1.0"))
            .set("X-LOPM-Signature", "deadbeef")
            .send_bytes(body)
            .unwrap();
        assert_eq!(response.status(), 201);

        let response = ureq::get(&format!("{url}/packages/pons/0.1.0")).call().unwrap();
        assert_eq!(response.header("X-LOPM-Signature"), Some("deadbeef"));
        let mut received = Vec::new();
        response.into_reader().read_to_end(&mut received).unwrap();
        assert_eq!(received, body);

        let index = ureq::get(&format!("{url}/index.json")).call().unwrap().into_string().unwrap();
        assert!(index.contains("\"name\":\"pons\""));
        assert!(index.contains("\"0.1.0\""));
    }

    #[test]
    fn resolves_latest() {
        let root = temp_root();
        let (url, _) = start(RegistryConfig::new(&root));
        for version in ["0.9.0", "0.10.0"] {
            ureq::put(&format!("{url}/packages/pons/{version}"))
                .send_bytes(version.as_bytes())
                .unwrap();
        }
        let response = ureq::get(&format!("{url}/packages/pons/latest")).call().unwrap();
        assert_eq!(response.into_string().unwrap(), "0.10.0");
    }

    #[test]
    fn requires_the_token_for_publish() {
        let root = temp_root();
        let (url, _) = start(RegistryConfig::new(&root).with_token("secret"));
        assert!(ureq::put(&format!("{url}/packages/pons/0.1.0"))
            .send_bytes(b"x")
            .is_err());
        let response = ureq::put(&format!("{url}/packages/pons/0.1.0"))
            .set("Authorization", "Bearer secret")
            .send_bytes(b"x")
            .unwrap();
        assert_eq!(response.status(), 201);
    }

    #[test]
    fn returns_404_for_unknown_packages() {
        let root = temp_root();
        let (url, _) = start(RegistryConfig::new(&root));
        let error = ureq::get(&format!("{url}/packages/missing/1.0.0"))
            .call()
            .unwrap_err();
        match error {
            ureq::Error::Status(status, _) => assert_eq!(status, 404),
            other => panic!("unexpected error: {other}"),
        }
    }
}
