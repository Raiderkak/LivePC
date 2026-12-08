# Third-party components / Сторонние компоненты

LIVEPC's own code is licensed under the MIT License (see `LICENSE`).
The components below are used as unmodified libraries and keep their own licenses.
Please check each project's page for the exact, current license text.

Собственный код LIVEPC распространяется по лицензии MIT (см. `LICENSE`).
Компоненты ниже используются как библиотеки без изменений и сохраняют свои лицензии.
Точный и актуальный текст лицензии смотрите на странице каждого проекта.

| Component | Used for | License | Source |
|---|---|---|---|
| egui / eframe | user interface (Rust) | MIT OR Apache-2.0 | https://github.com/emilk/egui |
| winreg | Windows registry access (Rust) | MIT | https://github.com/gentoo90/winreg-rs |
| windows-sys | Windows API bindings (Rust) | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| embed-manifest, winresource | embedding the manifest and icon at build time | MIT (build-time only) | https://crates.io/crates/embed-manifest, https://crates.io/crates/winresource |
| LibreHardwareMonitorLib | hardware sensors in `sensors/` helper | MPL-2.0 | https://github.com/LibreHardwareMonitor/LibreHardwareMonitor |

## Notes

- **LibreHardwareMonitorLib** is licensed under the Mozilla Public License 2.0. LIVEPC uses it **unmodified**,
  in a separate helper executable (`sensors\LivePcSensors.exe`); its source code is available at the link above.
  It brings its own dependencies (for example HidSharp and the `System.*` support packages), which are
  restored by NuGet at build time under their own licenses.
- **PawnIO** (https://pawnio.eu) is an optional, separately installed driver with its own terms.
  LIVEPC does **not** include or redistribute it; it only offers to install it from the official source
  with the user's explicit consent.
- Windows, Microsoft Store, Microsoft Defender, OneDrive, Xbox and other names are trademarks of their
  respective owners. LIVEPC is not affiliated with or endorsed by Microsoft or any other vendor.
