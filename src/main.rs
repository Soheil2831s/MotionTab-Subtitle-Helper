#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use flate2::read::GzDecoder;
use serde::Serialize;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tiny_http::{Header, Method, Response, Server, StatusCode};

const BIND_ADDR: &str = "127.0.0.1:47625";
const HELPER_VERSION: &str = "1.0.0";

const MODEL_FILENAME: &str = "en-fa.tzf";
const MODEL_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-fa.tzf.gz";
const VAD_FILENAME: &str = "silero_vad.onnx";
const VAD_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz";
const LID_FILENAME: &str = "tinylid.bin";
const LID_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/tinylid.bin.gz";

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
    language: String,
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

fn vad_path() -> PathBuf {
    models_dir().join(VAD_FILENAME)
}

fn lid_path() -> PathBuf {
    models_dir().join(LID_FILENAME)
}

fn is_model_installed() -> bool {
    let asr_ok = fs::metadata(model_path()).map(|m| m.len() > 10_000_000).unwrap_or(false);
    let vad_ok = fs::metadata(vad_path()).map(|m| m.len() > 50_000).unwrap_or(false);
    asr_ok && vad_ok
}

fn download_and_gunzip(url: &str, dest: &Path) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir failed: {e}"))?;
    }
    let tmp = dest.with_extension("part");
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("download failed ({url}): {e}"))?;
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

fn decode_pcm16_wav(wav: &[u8]) -> Result<Vec<f32>, String> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("invalid_wav_header".to_string());
    }
    let mut pos = 12;
    let mut channels: u16 = 1;
    let mut bits_per_sample: u16 = 16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size = u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        pos += 8;
        if pos + size > wav.len() {
            break;
        }
        if id == b"fmt " && size >= 16 {
            channels = u16::from_le_bytes([wav[pos + 2], wav[pos + 3]]).max(1);
            bits_per_sample = u16::from_le_bytes([wav[pos + 14], wav[pos + 15]]);
        } else if id == b"data" {
            data_slice = Some(&wav[pos..pos + size]);
            break;
        }
        pos += size + (size % 2);
    }

    let raw = data_slice.ok_or_else(|| "missing_wav_data_chunk".to_string())?;
    if bits_per_sample != 16 {
        return Err(format!("unsupported_bits_per_sample: {bits_per_sample}"));
    }
    let frame_bytes = (channels as usize) * 2;
    let mut out = Vec::with_capacity(raw.len() / frame_bytes);
    for frame in raw.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for ch in 0..channels as usize {
            let s = i16::from_le_bytes([frame[ch * 2], frame[ch * 2 + 1]]) as f32 / 32768.0;
            sum += s;
        }
        out.push((sum / channels as f32).clamp(-1.0, 1.0));
    }
    Ok(out)
}

fn run_transcribe(wav_bytes: &[u8]) -> Result<TranscribeResponse, String> {
    if !is_model_installed() {
        return Err("model_not_installed".to_string());
    }
    let pcm = decode_pcm16_wav(wav_bytes)?;
    if pcm.is_empty() {
        return Ok(TranscribeResponse {
            ok: true,
            language: "fa".to_string(),
            text: String::new(),
            words: Vec::new(),
        });
    }

    let models = tinyasr::Models::load_file(model_path(), vad_path())
        .map_err(|e| format!("model_load_failed: {e}"))?;

    let mut lang = "fa".to_string();
    if let Ok(lid_bytes) = fs::read(lid_path()) {
        if let Ok(mut lid) = tinyasr::lid::Model::from_bytes(&lid_bytes) {
            if let Ok(vad_bytes) = fs::read(vad_path()) {
                let _ = lid.set_vad(&vad_bytes);
            }
            let candidates = ["fa", "en"];
            if let Some((detected, _prob)) = lid.detect(&pcm, &candidates) {
                lang = detected;
            }
        }
    }

    let mut tr = tinyasr::Transcription::new(&models, &lang, tinyasr::DEFAULT_BEAM)
        .map_err(|e| format!("transcription_init_failed: {e}"))?;
    tr.push(&pcm);
    tr.finish();

    let mut words = Vec::new();
    let mut text = String::new();
    for piece in tr {
        for w in piece {
            let t = w.text.trim().to_string();
            if t.is_empty() {
                continue;
            }
            if !text.is_empty() && !w.join {
                text.push(' ');
            }
            text.push_str(&t);
            words.push(WordItem {
                text: t,
                start: w.start as f64,
                end: (w.end as f64).max(w.start as f64 + 0.05),
            });
        }
    }

    Ok(TranscribeResponse { ok: true, language: lang, text, words })
}

fn download_all_models() -> Result<u64, String> {
    let mut total = 0u64;
    if !fs::metadata(model_path()).map(|m| m.len() > 10_000_000).unwrap_or(false) {
        total += download_and_gunzip(MODEL_URL, &model_path())?;
    }
    if !fs::metadata(vad_path()).map(|m| m.len() > 50_000).unwrap_or(false) {
        total += download_and_gunzip(VAD_URL, &vad_path())?;
    }
    if !fs::metadata(lid_path()).map(|m| m.len() > 50_000).unwrap_or(false) {
        if let Ok(b) = download_and_gunzip(LID_URL, &lid_path()) {
            total += b;
        }
    }
    Ok(total)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|a| a == "--download-model") {
        match download_all_models() {
            Ok(bytes) => println!("Downloaded bilingual TinyASR models ({bytes} bytes)"),
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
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
                    tinyasr_installed: true,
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
                match download_all_models() {
                    Ok(bytes) => {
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
                        let code = if err == "model_not_installed" { 409 } else { 500 };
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
