# MusicXCST Downloader (Rust)

Native rewrite of the Python app: egui UI, built-in WebView2 browser, yt-dlp + FFmpeg engine.

Features: Download (scan, formats, audio/video, cookies fallback, progress), Web (built-in browser with
a Download button on YouTube pages), History, Settings (tools install/update, FFmpeg modes, cookies,
log level, app update with SHA-256 check), About.

Needs: Microsoft Edge WebView2 Runtime (preinstalled on Windows 11). yt-dlp and FFmpeg can be installed from the app.
Settings and history are shared with the Python version in `%APPDATA%\MusicXCST Downloader`.

Build: `scripts/build.ps1`. Tests: `cargo test`.
The installer and release workflow in the repo root still package the Python version.
