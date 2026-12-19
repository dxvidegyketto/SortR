# Sortr

A lightweight Windows desktop utility that automatically monitors, renames, and organizes your screenshots in real time. Built with **Tauri** (Rust + HTML/CSS/JavaScript) and designed with a clean, dark-mode interface.

## Features

- **Real-Time Folder Watching** — Automatically detects new screenshots (`Win + Shift + S`, `PrtSc`, etc.) in your chosen directory and organizes them instantly.
- **Customizable Naming Rules** — Toggle date, time, active app name, and original filename with custom separators (`_`, `-`, or space) and a live filename preview.
- **Automatic Subfolders** — Optionally sort screenshots into per-app subfolders.
- **Bulk Sort** — Retroactively organize and rename existing screenshots already sitting in your watched folder based on their modification date.
- **History & Thumbnail Previews** — View recently sorted images with cached thumbnail previews; click any thumbnail to open it in the default image viewer.
- **One-Click Copy to Clipboard** — Copy any sorted screenshot directly to your clipboard for quick pasting into Discord, browsers, or docs.
- **Search & Quick Actions** — Filter history by filename or app name, jump straight to the containing folder, undo individual moves, or clear the history list without deleting any files.
- **System Tray & Windows Startup** — Optionally launch on Windows startup and run silently in the background via the system tray.

## Tech Stack

- **Backend:** Rust, Tauri, `notify`, `chrono`, `windows-sys`
- **Frontend:** Vanilla HTML, CSS, JavaScript

## Getting Started

### Prerequisites

- [Node.js](https://nodejs.org/)
- [Rust](https://www.rust-lang.org/tools/install) (with MSVC build tools on Windows)
- WebView2 (pre-installed on Windows 11 / modern Windows 10)

### Development & Build

1. Install dependencies:
   ```bash
   npm install