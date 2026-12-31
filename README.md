# MotionTab TinyASR Helper (GPL-3.0)

Standalone, open-source **GPL-3.0** local speech-to-text helper service powered by [TinyASR](https://github.com/dkaraush/tinyasr) and Telegram's single bilingual Persian & English model (`models/en-fa.tzf.gz`, ~28.7 MB) from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR).

- Runs strictly on **local loopback** `http://127.0.0.1:47625` (no audio is ever uploaded to any server).
- **Single bilingual model** (`en-fa.tzf.gz`): downloaded **once** and shared across Chrome, Firefox, Windows Premiere Pro, and Linux Premiere Pro.
- Separate process from the closed-source MotionTab extension and Premiere Pro plugin, complying cleanly with **GPL-3.0**.

## راهنمای فارسی

این برنامه یک سرویس مستقل و متن‌باز (با مجوز GPL-3.0) است که فقط روی آدرس محلی `127.0.0.1:47625` اجرا می‌شود تا مدل دو زبانه فارسی و انگلیسی TinyASR (حجم حدود ۲۹ مگابایت) را روی سیستم خودتان اجرا کند.

### ساخت خودکار نسخه ویندوز، لینوکس و مک (GitHub Actions)
1. این پوشه را در یک مخزن عمومی GitHub آپلود کنید (مثلاً `MotionTab-TinyASR-Helper`).
2. یک تگ مثل `v1.0.1` بزنید و push کنید:
   ```bash
   git init
   git add .
   git commit -m "Add macOS builds (arm64 & x64)"
   git branch -M main
   git remote add origin https://github.com/<your-user>/MotionTab-TinyASR-Helper.git
   git push -u origin main
   git tag v1.0.1
   git push origin v1.0.1
   ```
3. GitHub Actions به صورت خودکار فایل‌های اجرایی **ویندوز (`.exe`)، لینوکس (`x64`)، مک Apple Silicon (`arm64`) و مک اینتل (`x64`)** را می‌سازد و در بخش **Releases** قرار می‌دهد.

> نکته macOS: به دلیل Gatekeeper اپل، روی مک بدون امضای Apple Developer ممکن است کاربر یک بار نیاز به اجرای `chmod +x` و `xattr -d com.apple.quarantine` (یا Right-Click → Open) داشته باشد.

## Local HTTP API (`127.0.0.1:47625`)

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/status` | Returns helper status, TinyASR availability, and whether `en-fa.tzf.gz` is installed locally. |
| `POST` | `/download-model` | Downloads `models/en-fa.tzf.gz` (~28.7 MB) and `models/tinypar.tpar.gz` (~0.7 MB) once into local app data. |
| `POST` | `/transcribe` | Accepts raw 16 kHz mono WAV audio bytes (`application/octet-stream` or `audio/wav`) and returns `{ ok, text, words }`. |

## Attribution & License

- **TinyASR Engine:** https://github.com/dkaraush/tinyasr (GPL-3.0)
- **Bilingual Model (`en-fa.tzf.gz`):** https://huggingface.co/TelegramMessenger/TinyASR (GPL-3.0)
- **Helper Wrapper:** GPL-3.0 — see [LICENSE](LICENSE).
