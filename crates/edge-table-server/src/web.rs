//! The table's web bundle (spec "The browser client"): the content-hashed build of the web
//! package, served on the Table Server's own origin. The whole directory is read into memory
//! once at start, so a request can only ever name a file that was in the build: there is no
//! path resolution on the filesystem per request, and nothing outside the bundle is
//! reachable.
//!
//! `index.html` is served at `/` and never cached; hashed assets are immutable. Every
//! response carries a strict Content-Security-Policy (no third-party script, no inline
//! script, sockets only to this origin) and `nosniff`.
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// The largest bundle read (the spec's first-load budget is 6 MB).
pub const MAX_BUNDLE: u64 = 16 * 1024 * 1024;

/// One file of the bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub content_type: &'static str,
    /// The `Cache-Control` value.
    pub cache: &'static str,
    pub body: Vec<u8>,
}

/// The bundle, keyed by URL path (`/`, `/assets/index-1a2b3c.js`).
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    files: BTreeMap<String, Asset>,
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(&entry.path(), out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

impl Bundle {
    /// Reads every regular file under `dir` (symbolic links are not followed). The
    /// directory must hold an `index.html`.
    ///
    /// # Errors
    /// The directory cannot be read, has no `index.html`, or exceeds [`MAX_BUNDLE`].
    pub fn load(dir: &Path) -> io::Result<Self> {
        let mut paths = Vec::new();
        walk(dir, &mut paths)?;
        let mut files = BTreeMap::new();
        let mut total = 0_u64;
        for path in paths {
            let relative = path
                .strip_prefix(dir)
                .map_err(io::Error::other)?
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let body = fs::read(&path)?;
            total += body.len() as u64;
            if total > MAX_BUNDLE {
                return Err(io::Error::other("the web bundle exceeds 16 MiB"));
            }
            let (url, cache) = if relative == "index.html" {
                ("/".to_owned(), "no-cache")
            } else if relative.starts_with("assets/") {
                (
                    format!("/{relative}"),
                    "public, max-age=31536000, immutable",
                )
            } else {
                (format!("/{relative}"), "no-cache")
            };
            files.insert(
                url,
                Asset {
                    content_type: content_type(&path),
                    cache,
                    body,
                },
            );
        }
        if !files.contains_key("/") {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} has no index.html", dir.display()),
            ));
        }
        Ok(Self { files })
    }

    /// The asset at URL `path` (its query string ignored), if the bundle has it.
    #[must_use]
    pub fn get(&self, path: &str) -> Option<&Asset> {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let path = if path == "/index.html" { "/" } else { path };
        self.files.get(path)
    }
}

/// The policy every page response carries: scripts, styles, fonts and images from this
/// origin only (no inline or third-party script, no `eval`), no plugins, no framing, no
/// form posts, and sockets only to this origin (`wss://` when it is served over HTTPS
/// through `tailscale serve`, `ws://` on loopback).
#[must_use]
pub fn content_security_policy(host: &str, secure: bool) -> String {
    let socket = if secure { "wss" } else { "ws" };
    format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
         font-src 'self'; connect-src 'self' {socket}://{host}; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'none'; object-src 'none'"
    )
}
