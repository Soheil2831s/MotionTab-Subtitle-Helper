use flate2::read::GzDecoder;
use serde::Serialize;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Response, Server, StatusCode};

const BIND_ADDR: &str = "127.0.0.1:47625";
const HELPER_VERSION: &str = "1.0.0";
const MODEL_FILENAME: &str = "en-fa.tzf";
const MODEL_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-fa.tzf.gz";
const PARSER_FILENAME: &str = "tinypar.tpar";
const PARSER_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/tinypar.tpar.gz";

#[derive(Serialize)]
struct StatusResponse {
    ok: bool,
    version: &'static str,
    engine: &'static str,
    model: &'static str,
    model_installed: bool,
    tinyasr_installed: bool,
    model_size_bytes: u64,
    model_dir: String,
}

#[derive(Serialize)]
struct WordItem {
    text: String,
    start: f64,
    end: f64,
}

#[derive(Serialize)]
struct TranscribeResponse {
    ok: bool,
    text: String,
    words: Vec<WordItem>,
}

fn data_dir() -> PathBuf {
    if let Ok(custom) = env::var("MOTIONTAB_TINYASR_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "windows")]
    {
        return base.join("MotionTab").join("TinyASR");
    }
    #[cfg(not(target_os = "windows"))]
    {
        return base.join("motiontab-tinyasr");
    }
}

fn models_dir() -> PathBuf {
    data_dir().join("models")
}

fn model_path() -> PathBuf {
    models_dir().join(MODEL_FILENAME)
}

fn parser_path() -> PathBuf {
    models_dir().join(PARSER_FILENAME)
}

fn tinyasr_bin() -> Option<PathBuf> {
    let exe_name = if cfg!(target_os = "windows") { "tinyasr.exe" } else { "tinyasr" };
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(exe_name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let local = data_dir().join(exe_name);
    if local.is_file() {
        return Some(local);
    }
    None
}

fn is_model_installed() -> bool {
    fs::metadata(model_path()).map(|m| m.len() > 10_000_000).unwrap_or(false)
}

fn download_and_gunzip(url: &str, dest: &Path) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir failed: {e}"))?;
    }
    let tmp = dest.with_extension("part");
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("download failed: {e}"))?;
    let mut reader = resp.into_reader();
    let mut gz_bytes = Vec::new();
    reader
        .read_to_end(&mut gz_bytes)
        .map_err(|e| format!("read failed: {e}"))?;

    let mut decoder = GzDecoder::new(&gz_bytes[..]);
    let mut out = File::create(&tmp).map_err(|e| format!("temp create failed: {e}"))?;
    let bytes = io::copy(&mut decoder, &mut out).map_err(|e| format!("gunzip failed: {e}"))?;
    out.flush().map_err(|e| format!("flush failed: {e}"))?;
    drop(out);

    fs::rename(&tmp, dest).map_err(|e| format!("rename failed: {e}"))?;
    Ok(bytes)
}

fn ensure_cors_headers(origin: Option<&str>) -> Vec<Header> {
    let allow = match origin {
        Some(o)
            if o.starts_with("chrome-extension://")
                || o.starts_with("moz-extension://")
                || o.starts_with("http://127.0.0.1")
                || o.starts_with("http://localhost")
                || o == "null" =>
        {
            o
        }
        _ => "null",
    };
    vec![
        Header::from_bytes(&b"Access-Control-Allow-Origin"[..], allow.as_bytes()).unwrap(),
        Header::from_bytes(&b"Access-Control-Allow-Methods"[..], &b"GET, POST, OPTIONS"[..]).unwrap(),
        Header::from_bytes(&b"Access-Control-Allow-Headers"[..], &b"Content-Type"[..]).unwrap(),
        Header::from_bytes(&b"Access-Control-Allow-Private-Network"[..], &b"true"[..]).unwrap(),
        Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap(),
    ]
}

fn json_response(status: u16, body: &str, cors: &[Header]) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut resp = Response::from_string(body.to_string()).with_status_code(StatusCode(status));
    for h in cors {
        resp = resp.with_header(h.clone());
    }
    resp
}

fn parse_tinyasr_output(stdout: &str, duration_hint: f64) -> TranscribeResponse {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(stdout) {
        let mut words = Vec::new();
        if let Some(arr) = val.get("words").and_then(|v| v.as_array()) {
            for item in arr {
                let text = item.get("text").or_else(|| item.get("word")).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                if text.is_empty() {
                    continue;
                }
                let start = item.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let end = item.get("end").and_then(|v| v.as_f64()).unwrap_or(start + 0.35);
                words.push(WordItem { text, start, end });
            }
        }
        let text = val
            .get("text")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        if !words.is_empty() || !text.is_empty() {
            return TranscribeResponse { ok: true, text, words };
        }
    }

    // Fallback: plain-text output split proportionally across audio duration.
    let text = stdout.trim().to_string();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let step = if tokens.is_empty() { 0.4 } else { (duration_hint.max(1.0)) / (tokens.len() as f64) };
    let words = tokens
        .iter()
        .enumerate()
        .map(|(i, tok)| WordItem {
            text: (*tok).to_string(),
            start: i as f64 * step,
            end: (i as f64 + 1.0) * step,
        })
        .collect();
    TranscribeResponse { ok: true, text, words }
}

fn estimate_wav_duration_sec(wav_bytes: &[u8]) -> f64 {
    if wav_bytes.len() <= 44 {
        return 1.0;
    }
    // 16 kHz mono 16-bit PCM = 32000 bytes/sec
    ((wav_bytes.len() - 44) as f64 / 32000.0).max(0.5)
}

fn run_transcribe(wav_bytes: &[u8]) -> Result<TranscribeResponse, String> {
    let bin = tinyasr_bin().ok_or_else(|| "tinyasr_binary_missing".to_string())?;
    let model = model_path();
    if !is_model_installed() {
        return Err("model_not_installed".to_string());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tmp_wav = env::temp_dir().join(format!("mt-tinyasr-{stamp}.wav"));
    fs::write(&tmp_wav, wav_bytes).map_err(|e| format!("temp_write_failed: {e}"))?;

    let mut cmd = Command::new(&bin);
    cmd.arg("--model").arg(&model).arg("--input").arg(&tmp_wav);
    let parser = parser_path();
    if parser.is_file() {
        cmd.arg("--punct").arg(&parser);
    }
    let output = cmd.output();
    let _ = fs::remove_file(&tmp_wav);

    let out = output.map_err(|e| format!("tinyasr_exec_failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "tinyasr_failed".to_string() } else { err });
    }
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    Ok(parse_tinyasr_output(&stdout, estimate_wav_duration_sec(wav_bytes)))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--download-model") {
        match download_and_gunzip(MODEL_URL, &model_path()) {
            Ok(bytes) => println!("Downloaded en-fa.tzf ({bytes} bytes)"),
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        let _ = download_and_gunzip(PARSER_URL, &parser_path());
        return;
    }

    let server = Server::http(BIND_ADDR).expect("Failed to bind 127.0.0.1:47625");
    println!("MotionTab TinyASR Helper v{HELPER_VERSION} listening on http://{BIND_ADDR}");
    println!("Model directory: {}", models_dir().display());

    for mut req in server.incoming_requests() {
        let origin = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Origin"))
            .map(|h| h.value.as_str().to_string());
        let cors = ensure_cors_headers(origin.as_deref());

        if req.method() == &Method::Options {
            let _ = req.respond(json_response(204, "", &cors));
            continue;
        }

        let url = req.url().split('?').next().unwrap_or("/");
        match (req.method(), url) {
            (&Method::Get, "/status") => {
                let size = fs::metadata(model_path()).map(|m| m.len()).unwrap_or(0);
                let payload = StatusResponse {
                    ok: true,
                    version: HELPER_VERSION,
                    engine: "tinyasr",
                    model: "en-fa",
                    model_installed: is_model_installed(),
                    tinyasr_installed: tinyasr_bin().is_some(),
                    model_size_bytes: size,
                    model_dir: models_dir().display().to_string(),
                };
                let body = serde_json::to_string(&payload).unwrap_or_else(|_| "{\"ok\":false}".into());
                let _ = req.respond(json_response(200, &body, &cors));
            }
            (&Method::Post, "/download-model") => {
                if is_model_installed() {
                    let _ = req.respond(json_response(200, "{\"ok\":true,\"already_installed\":true}", &cors));
                    continue;
                }
                match download_and_gunzip(MODEL_URL, &model_path()) {
                    Ok(bytes) => {
                        let _ = download_and_gunzip(PARSER_URL, &parser_path());
                        let body = format!("{{\"ok\":true,\"bytes\":{bytes},\"model\":\"en-fa\"}}");
                        let _ = req.respond(json_response(200, &body, &cors));
                    }
                    Err(err) => {
                        let body = serde_json::json!({ "ok": false, "error": err }).to_string();
                        let _ = req.respond(json_response(500, &body, &cors));
                    }
                }
            }
            (&Method::Post, "/transcribe") => {
                let mut wav_bytes = Vec::new();
                if let Err(e) = req.as_reader().read_to_end(&mut wav_bytes) {
                    let body = serde_json::json!({ "ok": false, "error": format!("read_failed: {e}") }).to_string();
                    let _ = req.respond(json_response(400, &body, &cors));
                    continue;
                }
                match run_transcribe(&wav_bytes) {
                    Ok(res) => {
                        let body = serde_json::to_string(&res).unwrap_or_else(|_| "{\"ok\":false}".into());
                        let _ = req.respond(json_response(200, &body, &cors));
                    }
                    Err(err) => {
                        let code = if err == "model_not_installed" || err == "tinyasr_binary_missing" { 409 } else { 500 };
                        let body = serde_json::json!({ "ok": false, "error": err }).to_string();
                        let _ = req.respond(json_response(code, &body, &cors));
                    }
                }
            }
            _ => {
                let _ = req.respond(json_response(404, "{\"ok\":false,\"error\":\"not_found\"}", &cors));
            }
        }
    }
}
