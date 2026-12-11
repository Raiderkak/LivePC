<p align="center">
  <img src="assets/livepc_256.png" alt="LIVEPC" width="128">
</p>

<h1 align="center">LIVEPC</h1>

<p align="center">
  <b>Optimizer, cleaner and live monitor for Windows 10/11 — with a plain-language explanation for every switch.</b>
</p>

<p align="center">
  <b>English</b> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/Raiderkak/LivePC/actions/workflows/build.yml"><img src="https://github.com/Raiderkak/LivePC/actions/workflows/build.yml/badge.svg" alt="Build"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4?logo=windows&logoColor=white" alt="Windows 10 | 11">
  <img src="https://img.shields.io/badge/built%20with-Rust-DEA584?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/UI-egui-5C7CFF" alt="egui">
  <img src="https://img.shields.io/badge/status-early%20version-orange" alt="Early version">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="License: MIT"></a>
</p>

<!--
Add screenshots to the /docs folder and uncomment:
<p align="center"><img src="docs/dashboard.png" width="860" alt="Dashboard"></p>
-->

---

## ✨ What it does

| | |
|---|---|
| 📊 **Live dashboard** | CPU / GPU / RAM gauges with history, the programs that load them (like Task Manager, but grouped by app), per-core load, and one column per component with temperatures, fans, power and VRAM. |
| 🛡️ **Services & privacy** | ~45 switches: telemetry, Recall / Copilot / Click to Do, ads and "suggestions", widgets, unneeded services. Next to every switch it says whether the service or feature is **running or disabled**. |
| 🚀 **Startup & boot time** | Everything that starts with Windows (registry, startup folders, scheduled tasks, third-party services) with on/off switches — plus your **real Windows boot time** and a **before/after comparison** after you change things. |
| 🧹 **Disk cleaner** | Temp files, update and Delivery Optimization caches, thumbnails, crash dumps, shader caches, browser caches (Chrome / Edge / Brave / Firefox), recycle bin, WinSxS cleanup. Scan first, then pick what to remove. |
| 🗂️ **Registry cleaner** | Conservative: only entries that provably point to files that no longer exist. A `.reg` **backup is created before anything is deleted**, and one button restores it. |
| 📦 **Programs** | Installed programs (including hidden components), uninstall **with leftover cleanup**, and a **force remove** for stubborn apps that won't uninstall. Microsoft Store apps from other publishers too. |
| 🪟 **Windows apps** | Remove pre-installed apps (Xbox, News, Weather, Teams, Clipchamp …) and switch off built-in components (Defender, SmartScreen, OneDrive sync, Edge background mode). |
| 🔌 **Drivers** | Find and install driver updates through the **official Windows Update** channel, scan and remove old driver versions (each one is backed up first), browse installed drivers and problem devices. |
| 🗃️ **Disk analyzer** | Folder sizes with drill-down, the 60 biggest files, and a duplicate finder (verified byte by byte; deleted copies go to the Recycle Bin). |
| 🔄 **Program updates** | Outdated apps and one-click updates through the official `winget`. |
| 🎮 **Game mode** | High-performance power plan, Game DVR off, chosen services paused — and everything is restored afterwards. |
| 🩺 **Health & security** | Drive wear / temperature / errors, laptop battery wear, `sfc` and `DISM`, and a protection checkup (Defender, firewall, UAC, BitLocker, RDP, SMBv1, Secure Boot, TPM). |
| ⚙️ **Processes, journal, schedule** | Process list with "lower priority" / "end task", a **change journal with undo**, weekly auto-clean, start with Windows, and an exportable PC report. |
| 💡 **Explains everything** | A **"?"** button next to each item says in plain words what it is, what changes, and whether you should enable it. Every tab starts with a short "how to use this" card. |

## 🔒 Designed to be safe

- **Restore point** button, and one is created automatically before driver installs.
- **Backups before changes**: registry keys are exported to `.reg`, old drivers are exported before deletion.
- **Everything is reversible** where possible: turning a switch off restores the Windows default; startup items are only flagged (the same way Task Manager does it), never deleted.
- **Confirmations** for anything risky, and risky items are marked **"caution"**.
- **Hard limits**: force removal refuses Microsoft components, drivers and system packages; cleaning never touches Documents, Downloads, passwords or bookmarks; Prefetch and the Windows Installer cache are left alone on purpose.
- **Defender honesty**: if Tamper Protection is on, Windows ignores Defender policy changes — LIVEPC tells you instead of pretending it worked.

## 📥 Download & run

1. Open the **[Actions](https://github.com/Raiderkak/LivePC/actions)** tab → latest successful **Build LIVEPC** run → **Artifacts** → **LIVEPC** (or grab the zip from **Releases** if a release exists).
2. Unzip it. You get `livepc.exe` and a `sensors` folder — **keep them together**.
3. Run `livepc.exe` and accept the UAC prompt (administrator rights are required to change services, the registry and system folders).

> **SmartScreen / antivirus:** the file is not code-signed and it changes services and the registry, so Windows or your antivirus may warn about it. That is expected for this kind of tool — you can build it yourself from the source below.

**Requirements:** Windows 10 (1903+) or Windows 11, 64-bit. .NET Framework 4.8 (built into these Windows versions) is used by the sensor helper; nothing else needs to be installed.

## 🌡️ About CPU temperature

Windows does not expose CPU temperature to normal programs — it is read from a CPU register that only kernel code can access. That is why every monitoring tool ships or installs a driver.

LIVEPC reads **GPU, drive, fan and load data without any driver**. For **CPU / motherboard temperatures** it offers (once, with your consent) to install **[PawnIO](https://pawnio.eu)** — a signed third-party driver that [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) also uses. It is optional; decline it and everything else keeps working. LIVEPC does **not** bundle or ship the driver itself.

## 🛠️ Build from source

Everything is built automatically by [GitHub Actions](.github/workflows/build.yml). To build locally on Windows:

```powershell
# 1) sensor helper (C#, .NET Framework 4.8, LibreHardwareMonitorLib)
dotnet build sensors/LivePcSensors.csproj -c Release -o dist/sensors

# 2) the app (Rust stable + Visual Studio C++ Build Tools)
cargo build --release
copy target\release\livepc.exe dist\
```

Run `dist\livepc.exe` (keep `dist\sensors` next to it).

<details>
<summary><b>Project layout</b></summary>

```
src/
  main.rs            window, sidebar with expandable categories
  app.rs             state, commands, background jobs
  theme.rs           dark theme, gauges, widgets
  pages*.rs          all tabs (dashboard, services, startup, disk, registry, programs, drivers)
  tweaks.rs          catalogue of privacy / service switches
  apps.rs            removable Windows apps
  programs.rs        installed programs, uninstall, leftovers, force removal
  startup.rs  boot.rs   startup manager and boot-time history
  cleaner.rs  registry.rs  disk and registry cleaners
  drivers.rs         Windows Update drivers, driver store
  monitor.rs  sensors.rs   live metrics and the sensor-helper client
  help.rs            plain-language explanations
sensors/             C# helper (LibreHardwareMonitorLib) – temperatures, fans, per-process usage
```
</details>

## ❓ FAQ

**Is it safe to press "Apply recommended"?**
It applies only the non-risky items and never the ones marked *caution*. Create a restore point first (one button) and you can roll back at any time.

**Will it make my PC faster?**
Disabling telemetry, background services and startup programs can reduce background load and boot time (the Startup tab measures it). Cleaning the registry will not make Windows noticeably faster — LIVEPC says so on that tab.

**Can I undo what it did?**
Switches: turn them off. Startup items: toggle them back. Registry cleanup: *Restore from backup*. Apps: *Restore* (best effort — some apps must be reinstalled from the Microsoft Store). Deleted folders cannot be recovered.

## 🙏 Built with

[egui / eframe](https://github.com/emilk/egui) · [LibreHardwareMonitorLib](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (MPL-2.0) · [winreg](https://github.com/gentoo90/winreg-rs) · [windows-sys](https://github.com/microsoft/windows-rs) · optional driver: [PawnIO](https://pawnio.eu)

## ⚠️ Disclaimer

LIVEPC is an early version made by a hobbyist and provided **as is, without warranty**. It changes system settings, the registry and files. Create a restore point first and use it at your own risk.

## 📄 License

LIVEPC is released under the **[MIT License](LICENSE)** — free to use, modify and share, as long as the copyright notice is kept.
Third-party components keep their own licenses, see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
