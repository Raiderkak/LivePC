//! Disk cleaner: temp files, caches, update leftovers, dumps, browser caches, recycle bin.
//!
//! Deliberately NOT touched: Prefetch (speeds up app start), C:\ProgramData\Package Cache and
//! C:\Windows\Installer (needed to repair/uninstall programs), user folders (Downloads, Documents),
//! cookies/passwords/history of browsers.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::sys;

#[derive(Clone)]
pub enum Spec {
    /// Delete everything inside this directory.
    Dir(String),
    /// Delete only files in `dir` whose name starts with one of the prefixes (no recursion).
    Prefixed { dir: String, prefixes: &'static [&'static str] },
    /// Delete one file.
    File(String),
    /// Browser profiles: for each profile directory delete the given cache sub-folders.
    Profiles { base: String, all_children: bool, caches: &'static [&'static str] },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Special {
    None,
    RecycleBin,
    Dism,
}

#[derive(Clone)]
pub struct Item {
    pub title: &'static str,
    pub desc: &'static str,
    pub caution: bool,
    pub specs: Vec<Spec>,
    /// Only files older than this many hours are removed (protects running installers).
    pub min_age_hours: u64,
    /// Services stopped while cleaning and started again afterwards.
    pub services: &'static [&'static str],
    pub special: Special,
}

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub bytes: u64,
    pub files: usize,
    pub failed: usize,
}

fn dir(p: &str) -> Spec {
    Spec::Dir(sys::expand_env(p))
}

fn item(
    title: &'static str,
    desc: &'static str,
    caution: bool,
    specs: Vec<Spec>,
    min_age_hours: u64,
    services: &'static [&'static str],
    special: Special,
) -> Item {
    Item { title, desc, caution, specs, min_age_hours, services, special }
}

pub fn all() -> Vec<Item> {
    use Special::None as N;
    let browser_caches: &[&str] = &["Cache", "Code Cache", "GPUCache"];
    vec![
        item("Временные файлы пользователя",
             "Папка %TEMP%. Удаляются файлы старше 24 часов, чтобы не задеть работающие установщики.",
             false, vec![dir("%TEMP%")], 24, &[], N),
        item("Временные файлы Windows",
             "C:\\Windows\\Temp, файлы старше 24 часов.",
             false, vec![dir("%SystemRoot%\\Temp")], 24, &[], N),
        item("Кэш обновлений Windows",
             "SoftwareDistribution\\Download: уже скачанные файлы обновлений. Службы обновления на время остановятся, затем запустятся.",
             false, vec![dir("%SystemRoot%\\SoftwareDistribution\\Download")], 0, &["wuauserv", "bits"], N),
        item("Кэш оптимизации доставки",
             "Файлы, которые Windows хранит для раздачи обновлений другим ПК. Могут занимать гигабайты.",
             false,
             vec![dir("%ProgramData%\\Microsoft\\Windows\\DeliveryOptimization\\Cache"),
                  dir("%SystemRoot%\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache")],
             0, &["DoSvc"], N),
        item("Интернет-кэш Windows (INetCache)",
             "Временные файлы встроенных компонентов и старых приложений.",
             false, vec![dir("%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache")], 0, &[], N),
        item("Кэш эскизов и значков",
             "thumbcache и iconcache. Windows пересоздаст их сама; часть файлов занята проводником и очистится после его перезапуска.",
             false,
             vec![Spec::Prefixed { dir: sys::expand_env("%LOCALAPPDATA%\\Microsoft\\Windows\\Explorer"),
                                   prefixes: &["thumbcache_", "iconcache_"] }],
             0, &[], N),
        item("Отчёты об ошибках Windows (WER)",
             "Уже отправленные или ненужные отчёты о сбоях.",
             false,
             vec![dir("%ProgramData%\\Microsoft\\Windows\\WER"), dir("%LOCALAPPDATA%\\Microsoft\\Windows\\WER")],
             0, &[], N),
        item("Дампы памяти и сбоев",
             "Minidump, MEMORY.DMP, CrashDumps. Нужны только для разбора синих экранов.",
             false,
             vec![dir("%SystemRoot%\\Minidump"), dir("%LOCALAPPDATA%\\CrashDumps"),
                  dir("%SystemRoot%\\LiveKernelReports"), Spec::File(sys::expand_env("%SystemRoot%\\MEMORY.DMP"))],
             0, &[], N),
        item("Кэш шейдеров DirectX и видеодрайверов",
             "D3DSCache, NVIDIA DXCache/GLCache, AMD DxCache. Игры пересоберут шейдеры при первом запуске (возможны недолгие подлагивания).",
             false,
             vec![dir("%LOCALAPPDATA%\\D3DSCache"), dir("%LOCALAPPDATA%\\NVIDIA\\DXCache"),
                  dir("%LOCALAPPDATA%\\NVIDIA\\GLCache"), dir("%LOCALAPPDATA%\\AMD\\DxCache")],
             0, &[], N),
        item("Кэш Google Chrome",
             "Только кэш страниц. Пароли, закладки и вход на сайтах не затрагиваются. Закройте браузер.",
             false,
             vec![Spec::Profiles { base: sys::expand_env("%LOCALAPPDATA%\\Google\\Chrome\\User Data"),
                                   all_children: false, caches: browser_caches }],
             0, &[], N),
        item("Кэш Microsoft Edge",
             "Только кэш страниц. Закройте браузер.",
             false,
             vec![Spec::Profiles { base: sys::expand_env("%LOCALAPPDATA%\\Microsoft\\Edge\\User Data"),
                                   all_children: false, caches: browser_caches }],
             0, &[], N),
        item("Кэш Brave",
             "Только кэш страниц. Закройте браузер.",
             false,
             vec![Spec::Profiles { base: sys::expand_env("%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data"),
                                   all_children: false, caches: browser_caches }],
             0, &[], N),
        item("Кэш Mozilla Firefox",
             "Папки cache2 всех профилей. Закройте браузер.",
             false,
             vec![Spec::Profiles { base: sys::expand_env("%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles"),
                                   all_children: true, caches: &["cache2"] }],
             0, &[], N),
        item("Журналы обновления и установки (CBS, DISM)",
             "Логи старше 7 дней. Пригодятся только при диагностике проблем с обновлениями.",
             true,
             vec![dir("%SystemRoot%\\Logs\\CBS"), dir("%SystemRoot%\\Logs\\DISM")],
             168, &[], N),
        item("Корзина",
             "Безвозвратно удаляет всё, что лежит в корзине. Проверьте её перед очисткой!",
             true, vec![], 0, &[], Special::RecycleBin),
        item("Хранилище компонентов WinSxS (DISM)",
             "Штатная очистка старых версий компонентов (StartComponentCleanup). Занимает несколько минут, прогресса нет, размер заранее неизвестен.",
             false, vec![], 0, &[], Special::Dism),
    ]
}

// ------------------------------------------------------------ walking

enum T {
    Dir(PathBuf),
    Prefixed(PathBuf, &'static [&'static str]),
    File(PathBuf),
}

fn targets(it: &Item) -> Vec<T> {
    let mut v = Vec::new();
    for spec in &it.specs {
        match spec {
            Spec::Dir(d) => v.push(T::Dir(PathBuf::from(d))),
            Spec::Prefixed { dir, prefixes } => v.push(T::Prefixed(PathBuf::from(dir), prefixes)),
            Spec::File(f) => v.push(T::File(PathBuf::from(f))),
            Spec::Profiles { base, all_children, caches } => {
                let Ok(rd) = fs::read_dir(base) else { continue };
                for e in rd.flatten() {
                    if !e.path().is_dir() {
                        continue;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    if *all_children || name == "Default" || name.starts_with("Profile ") {
                        for c in caches.iter() {
                            v.push(T::Dir(e.path().join(c)));
                        }
                    }
                }
            }
        }
    }
    v
}

fn old_enough(md: &fs::Metadata, min_age: Duration) -> bool {
    if min_age.is_zero() {
        return true;
    }
    match md.modified() {
        Ok(m) => SystemTime::now().duration_since(m).map(|d| d >= min_age).unwrap_or(false),
        Err(_) => false,
    }
}

fn remove_file(path: &std::path::Path, md: &fs::Metadata) -> bool {
    let mut perm = md.permissions();
    if perm.readonly() {
        perm.set_readonly(false);
        let _ = fs::set_permissions(path, perm);
    }
    fs::remove_file(path).is_ok()
}

/// Walks `root`; with `delete == false` only counts. Locked files are skipped silently.
fn visit(root: &std::path::Path, min_age: Duration, prefixes: &[&str], delete: bool) -> Stats {
    let mut st = Stats::default();
    let mut stack = vec![root.to_path_buf()];
    let mut dirs: Vec<PathBuf> = Vec::new();
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if prefixes.is_empty() {
                    stack.push(path.clone());
                    dirs.push(path);
                }
                continue;
            }
            if !prefixes.is_empty() {
                let n = entry.file_name().to_string_lossy().to_lowercase();
                if !prefixes.iter().any(|p| n.starts_with(p)) {
                    continue;
                }
            }
            let Ok(md) = entry.metadata() else { continue };
            if !old_enough(&md, min_age) {
                continue;
            }
            if delete {
                if remove_file(&path, &md) {
                    st.bytes += md.len();
                    st.files += 1;
                } else {
                    st.failed += 1;
                }
            } else {
                st.bytes += md.len();
                st.files += 1;
            }
        }
    }
    if delete {
        // remove now-empty sub-folders, deepest first (remove_dir fails on non-empty ones - that's fine)
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for d in dirs {
            let _ = fs::remove_dir(&d);
        }
    }
    st
}

fn run_targets(it: &Item, delete: bool) -> Stats {
    let min_age = Duration::from_secs(it.min_age_hours * 3600);
    let mut total = Stats::default();
    for t in targets(it) {
        let s = match t {
            T::Dir(p) => visit(&p, min_age, &[], delete),
            T::Prefixed(p, pre) => visit(&p, min_age, pre, delete),
            T::File(p) => match fs::metadata(&p) {
                Ok(md) if md.is_file() && old_enough(&md, min_age) => {
                    if !delete {
                        Stats { bytes: md.len(), files: 1, failed: 0 }
                    } else if remove_file(&p, &md) {
                        Stats { bytes: md.len(), files: 1, failed: 0 }
                    } else {
                        Stats { bytes: 0, files: 0, failed: 1 }
                    }
                }
                _ => Stats::default(),
            },
        };
        total.bytes += s.bytes;
        total.files += s.files;
        total.failed += s.failed;
    }
    total
}

// ------------------------------------------------------------ public API

fn recycle_bin_stats() -> Option<(u64, usize)> {
    let out = sys::ps(
        "$s = (New-Object -ComObject Shell.Application).NameSpace(10); $t = 0; $n = 0; \
         foreach ($i in $s.Items()) { $t += $i.Size; $n++ }; [string]$t; [string]$n",
    )
    .ok()?;
    let mut it = out.lines().map(|l| l.trim());
    let size = it.next()?.replace(',', ".").parse::<f64>().ok()? as u64;
    let n = it.next()?.parse::<usize>().ok()?;
    Some((size, n))
}

/// How much would be freed: `Some((bytes, files))`, or `None` when it cannot be known in advance.
pub fn scan(it: &Item) -> Option<(u64, usize)> {
    match it.special {
        Special::RecycleBin => recycle_bin_stats(),
        Special::Dism => None,
        Special::None => {
            let s = run_targets(it, false);
            Some((s.bytes, s.files))
        }
    }
}

fn service_running(name: &str) -> bool {
    sys::ps(&format!("(Get-Service -Name '{name}' -ErrorAction SilentlyContinue).Status"))
        .map(|s| s.trim() == "Running")
        .unwrap_or(false)
}

pub fn clean(it: &Item) -> Stats {
    match it.special {
        Special::RecycleBin => {
            let before = recycle_bin_stats().unwrap_or((0, 0));
            let _ = sys::ps("Clear-RecycleBin -Force -ErrorAction SilentlyContinue");
            Stats { bytes: before.0, files: before.1, failed: 0 }
        }
        Special::Dism => {
            match sys::run("dism.exe", &["/online", "/Cleanup-Image", "/StartComponentCleanup"]) {
                Ok(_) => Stats::default(),
                Err(_) => Stats { bytes: 0, files: 0, failed: 1 },
            }
        }
        Special::None => {
            let was_running: Vec<&str> = it.services.iter().copied().filter(|s| service_running(s)).collect();
            for s in &was_running {
                let _ = sys::run("net.exe", &["stop", s, "/y"]);
            }
            let st = run_targets(it, true);
            for s in &was_running {
                let _ = sys::run("net.exe", &["start", s]);
            }
            st
        }
    }
}
