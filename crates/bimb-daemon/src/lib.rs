use anyhow::{Context, Result, bail};
use bimb_core::{Project, compile_hyperframes};
use bimb_library::{CatalogFilter, ComponentCatalog, StyleLibrary};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::thread;

/// Shared read-only catalogs and style presets served by `bimb-daemon`.
#[derive(Debug, Clone)]
pub struct DaemonState {
    pub styles: StyleLibrary,
    pub catalog: ComponentCatalog,
}

impl DaemonState {
    pub fn load_default() -> Self {
        Self {
            styles: StyleLibrary::load_default(),
            catalog: ComponentCatalog::load_default(),
        }
    }
}

/// Minimal parsed HTTP/1.1 request line + query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
}

impl HttpRequest {
    pub fn parse(raw: &str) -> Result<Self> {
        let first_line = raw
            .lines()
            .next()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .context("empty HTTP request")?;

        let mut parts = first_line.split_whitespace();
        let method = parts.next().context("missing HTTP method")?.to_uppercase();
        let target = parts.next().context("missing HTTP request target")?;

        let (raw_path, raw_query) = match target.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (target, None),
        };

        let mut query = HashMap::new();
        if let Some(q) = raw_query {
            for pair in q.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (k, v) = match pair.split_once('=') {
                    Some((k, v)) => (percent_decode(k), percent_decode(v)),
                    None => (percent_decode(pair), String::new()),
                };
                if !k.is_empty() {
                    query.insert(k, v);
                }
            }
        }

        Ok(Self {
            method,
            path: percent_decode(raw_path),
            query,
        })
    }
}

/// Minimal HTTP/1.1 JSON response with CORS headers for local web clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status_code: u16,
    pub status_text: &'static str,
    pub body: String,
}

impl HttpResponse {
    pub fn json(status_code: u16, status_text: &'static str, value: &Value) -> Self {
        Self {
            status_code,
            status_text,
            body: serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string()),
        }
    }

    pub fn ok(value: &Value) -> Self {
        Self::json(200, "OK", value)
    }

    pub fn no_content() -> Self {
        Self {
            status_code: 204,
            status_text: "No Content",
            body: String::new(),
        }
    }

    pub fn bad_request(msg: impl AsRef<str>) -> Self {
        Self::json(400, "Bad Request", &json!({ "error": msg.as_ref() }))
    }

    pub fn not_found(msg: impl AsRef<str>) -> Self {
        Self::json(404, "Not Found", &json!({ "error": msg.as_ref() }))
    }

    pub fn internal_error(msg: impl AsRef<str>) -> Self {
        Self::json(
            500,
            "Internal Server Error",
            &json!({ "error": msg.as_ref() }),
        )
    }

    /// Serializes the response into HTTP/1.1 wire bytes with CORS headers.
    pub fn to_http_bytes(&self) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {} {}\r\n\
             Content-Type: application/json; charset=utf-8\r\n\
             Access-Control-Allow-Origin: *\r\n\
             Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type, Authorization\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\
             \r\n",
            self.status_code,
            self.status_text,
            self.body.len()
        );
        out.push_str(&self.body);
        out.into_bytes()
    }
}

/// Pure request router for `bimb-daemon` (directly unit-testable without sockets).
pub fn handle_request(req: &HttpRequest, state: &DaemonState) -> HttpResponse {
    if req.method == "OPTIONS" {
        return HttpResponse::no_content();
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/health") => HttpResponse::ok(&json!({
            "status": "ok",
            "service": "bimb-daemon"
        })),

        ("GET", "/styles") => match serde_json::to_value(state.styles.list()) {
            Ok(val) => HttpResponse::ok(&val),
            Err(err) => HttpResponse::internal_error(err.to_string()),
        },

        ("GET", "/catalog") => {
            let filter = CatalogFilter {
                category: req.query.get("category").cloned(),
                mood: req.query.get("mood").cloned(),
                layout: req.query.get("layout").cloned(),
                query: req
                    .query
                    .get("q")
                    .or_else(|| req.query.get("query"))
                    .cloned(),
            };
            let items = state.catalog.filter(&filter);
            match serde_json::to_value(items) {
                Ok(val) => HttpResponse::ok(&val),
                Err(err) => HttpResponse::internal_error(err.to_string()),
            }
        }

        ("GET", "/project") => {
            let Some(dir) = req.query.get("dir").filter(|s| !s.trim().is_empty()) else {
                return HttpResponse::bad_request("missing required query parameter `dir`");
            };
            match Project::load(Path::new(dir)) {
                Ok(project) => match serde_json::to_value(&project) {
                    Ok(val) => HttpResponse::ok(&val),
                    Err(err) => HttpResponse::internal_error(err.to_string()),
                },
                Err(err) => HttpResponse::not_found(format!("failed to load project: {err}")),
            }
        }

        ("POST", "/project/build") => handle_project_build(req, state),

        _ => HttpResponse::not_found(format!("route not found: {} {}", req.method, req.path)),
    }
}

fn handle_project_build(req: &HttpRequest, state: &DaemonState) -> HttpResponse {
    let Some(dir) = req.query.get("dir").filter(|s| !s.trim().is_empty()) else {
        return HttpResponse::bad_request("missing required query parameter `dir`");
    };
    let project_dir = Path::new(dir);

    let mut project = match Project::load(project_dir) {
        Ok(p) => p,
        Err(err) => {
            return HttpResponse::not_found(format!("failed to load project: {err}"));
        }
    };

    let requested_style = req
        .query
        .get("style")
        .filter(|s| !s.trim().is_empty())
        .map(String::as_str)
        .unwrap_or(project.active_style_id.as_str());

    let style = match state.styles.get(requested_style) {
        Ok(s) => s,
        Err(err) => return HttpResponse::not_found(err.to_string()),
    };

    project.active_style_id = style.id.clone();
    project.version += 1;

    let html = compile_hyperframes(&project, style);
    let index_path = project_dir.join("index.html");
    if let Err(err) = fs::write(&index_path, html) {
        return HttpResponse::internal_error(format!("failed to write index.html: {err}"));
    }

    if let Err(err) = project.save(project_dir) {
        return HttpResponse::internal_error(format!("failed to save project.json: {err}"));
    }

    let _ = project.snapshot_version(
        project_dir,
        format!("Built via bimb-daemon with style {}", style.display_name),
    );

    HttpResponse::ok(&json!({
        "id": project.id,
        "name": project.name,
        "version": project.version,
        "active_style_id": project.active_style_id,
        "duration_s": project.total_duration_s(),
        "index_html_path": index_path.display().to_string(),
        "updated_at": project.updated_at,
    }))
}

/// Starts a blocking local HTTP/JSON server on `addr` (e.g. `"127.0.0.1:7878"`).
pub fn serve(addr: &str, state: DaemonState) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .with_context(|| format!("failed to bind bimb-daemon listener on {addr}"))?;
    let shared = Arc::new(state);

    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let state = Arc::clone(&shared);
        thread::spawn(move || {
            let _ = handle_connection(stream, &state);
        });
    }
    bail!("listener stream terminated unexpectedly")
}

fn handle_connection(mut stream: TcpStream, state: &DaemonState) -> Result<()> {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf)?;
    if n == 0 {
        return Ok(());
    }
    let raw = String::from_utf8_lossy(&buf[..n]);
    let response = match HttpRequest::parse(&raw) {
        Ok(req) => handle_request(&req, state),
        Err(err) => HttpResponse::bad_request(err.to_string()),
    };
    stream.write_all(&response.to_http_bytes())?;
    stream.flush()?;
    Ok(())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimb_core::{CutSegment, MediaAsset};

    #[test]
    fn health_route_and_cors_headers() {
        let state = DaemonState::load_default();
        let req = HttpRequest::parse("GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let resp = handle_request(&req, &state);
        assert_eq!(resp.status_code, 200);

        let body: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(body["status"], "ok");
        assert_eq!(body["service"], "bimb-daemon");

        let wire = String::from_utf8(resp.to_http_bytes()).unwrap();
        assert!(wire.contains("Access-Control-Allow-Origin: *"));
        assert!(wire.contains("Access-Control-Allow-Methods: GET, POST, OPTIONS"));

        let opt = HttpRequest::parse("OPTIONS /catalog HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(handle_request(&opt, &state).status_code, 204);
    }

    #[test]
    fn styles_and_filtered_catalog_routes() {
        let state = DaemonState::load_default();

        let styles_req = HttpRequest::parse("GET /styles HTTP/1.1\r\n\r\n").unwrap();
        let styles_resp = handle_request(&styles_req, &state);
        assert_eq!(styles_resp.status_code, 200);
        let styles_json: Value = serde_json::from_str(&styles_resp.body).unwrap();
        assert!(styles_json.as_array().unwrap().len() >= 3);

        let cat_req =
            HttpRequest::parse("GET /catalog?category=SFX&q=whoosh HTTP/1.1\r\n\r\n").unwrap();
        let cat_resp = handle_request(&cat_req, &state);
        assert_eq!(cat_resp.status_code, 200);
        let cat_json: Value = serde_json::from_str(&cat_resp.body).unwrap();
        let arr = cat_json.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["id"], "sfx-whoosh-pop");
    }

    #[test]
    fn project_load_and_build_route_compiles_html_and_bumps_version() {
        let state = DaemonState::load_default();
        let temp_dir = std::env::temp_dir().join(format!(
            "bimb-daemon-project-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_dir);

        let mut project = Project::new("daemon-reel", "marker-pop");
        project.media.push(MediaAsset {
            id: "m1".into(),
            relative_path: "media/clip.mp4".into(),
            duration_s: 4.0,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            waveform_peaks: vec![],
        });
        project.cuts.push(CutSegment {
            id: "cut-1".into(),
            media_id: "m1".into(),
            source_start_s: 0.0,
            source_end_s: 2.5,
            timeline_start_s: 0.0,
        });
        project.save(&temp_dir).unwrap();

        let encoded_dir = temp_dir.to_string_lossy().replace(' ', "%20");

        let get_req =
            HttpRequest::parse(&format!("GET /project?dir={encoded_dir} HTTP/1.1\r\n\r\n"))
                .unwrap();
        let get_resp = handle_request(&get_req, &state);
        assert_eq!(get_resp.status_code, 200);
        let loaded: Value = serde_json::from_str(&get_resp.body).unwrap();
        assert_eq!(loaded["name"], "daemon-reel");
        assert_eq!(loaded["version"], 1);

        let build_req = HttpRequest::parse(&format!(
            "POST /project/build?dir={encoded_dir}&style=neon-kinetic HTTP/1.1\r\n\r\n"
        ))
        .unwrap();
        let build_resp = handle_request(&build_req, &state);
        assert_eq!(build_resp.status_code, 200);
        let built: Value = serde_json::from_str(&build_resp.body).unwrap();
        assert_eq!(built["version"], 2);
        assert_eq!(built["active_style_id"], "neon-kinetic");

        let html = fs::read_to_string(temp_dir.join("index.html")).unwrap();
        assert!(html.contains(r#"data-composition-id="bimb-reel""#));
        assert!(html.contains("media/clip.mp4"));

        let reloaded = Project::load(&temp_dir).unwrap();
        assert_eq!(reloaded.version, 2);
        assert_eq!(reloaded.active_style_id, "neon-kinetic");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn returns_400_and_404_for_invalid_requests() {
        let state = DaemonState::load_default();

        let missing_dir = HttpRequest::parse("GET /project HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(handle_request(&missing_dir, &state).status_code, 400);

        let unknown = HttpRequest::parse("GET /does-not-exist HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(handle_request(&unknown, &state).status_code, 404);
    }
}
