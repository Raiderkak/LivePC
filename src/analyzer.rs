//! Disk analyzer: folder sizes, biggest files, duplicate files (verified byte by byte before deletion).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::fs;
use std::io::Read;
use std::path::Path;

use crate::sys;

#[derive(Clone)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Clone)]
pub struct BigFile {
    pub path: String,
    pub size: u64,
}

#[derive(Clone)]
pub struct DupGroup {
    pub size: u64,
    pub files: Vec<String>,
}

pub fn drives() -> Vec<String> {
    (b'A'..=b'Z').map(|c| format!("{}:\\", c as char)).filter(|d| Path::new(d).exists()).collect()
}

fn dir_size(p: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                total += md.len();
            }
        }
    }
    total
}

/// Sizes of the immediate children of `path` (folders are measured recursively), biggest first.
pub fn list_children(path: &str, progress: &dyn Fn(&str)) -> Vec<Node> {
    let mut v = Vec::new();
    let Ok(rd) = fs::read_dir(path) else { return v };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let (size, is_dir) = if ft.is_dir() {
            progress(&name);
            (dir_size(&p), true)
        } else {
            (e.metadata().map(|m| m.len()).unwrap_or(0), false)
        };
        v.push(Node { name, path: p.display().to_string(), size, is_dir });
    }
    v.sort_by(|a, b| b.size.cmp(&a.size));
    v
}

pub fn big_files(root: &str, n: usize, progress: &dyn Fn(&str)) -> Vec<BigFile> {
    let mut heap: BinaryHeap<Reverse<(u64, String)>> = BinaryHeap::new();
    let mut stack = vec![Path::new(root).to_path_buf()];
    let mut seen = 0u64;
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                seen += 1;
                if seen % 20_000 == 0 {
                    progress(&d.display().to_string());
                }
                heap.push(Reverse((md.len(), e.path().display().to_string())));
                if heap.len() > n {
                    heap.pop();
                }
            }
        }
    }
    let mut v: Vec<BigFile> = heap.into_iter().map(|Reverse((size, path))| BigFile { path, size }).collect();
    v.sort_by(|a, b| b.size.cmp(&a.size));
    v
}

// ------------------------------------------------------------ duplicates

fn excluded(path_lower: &str) -> bool {
    const SKIP: [&str; 9] = [
        "\\windows\\",
        "\\program files\\",
        "\\program files (x86)\\",
        "\\programdata\\",
        "\\appdata\\",
        "\\$recycle.bin\\",
        "\\system volume information\\",
        "\\node_modules\\",
        "\\.git\\",
    ];
    SKIP.iter().any(|s| path_lower.contains(s))
}

fn hash_file(path: &str, limit: Option<usize>) -> Option<u64> {
    let mut f = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut h: u64 = 0xcbf29ce484222325;
    let mut read_total = 0usize;
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        for b in &buf[..n] {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        read_total += n;
        if let Some(l) = limit {
            if read_total >= l {
                break;
            }
        }
    }
    Some(h)
}

/// Byte-by-byte comparison, used as the last safety check before anything is deleted.
pub fn files_equal(a: &str, b: &str) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    if fa.metadata().map(|m| m.len()).ok() != fb.metadata().map(|m| m.len()).ok() {
        return false;
    }
    let mut ba = vec![0u8; 256 * 1024];
    let mut bb = vec![0u8; 256 * 1024];
    loop {
        let na = match fa.read(&mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let mut filled = 0;
        while filled < na {
            match fb.read(&mut bb[filled..na]) {
                Ok(0) => return false,
                Ok(n) => filled += n,
                Err(_) => return false,
            }
        }
        if ba[..na] != bb[..na] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

pub fn find_duplicates(root: &str, min_size: u64, progress: &dyn Fn(&str)) -> Vec<DupGroup> {
    let mut by_size: HashMap<u64, Vec<String>> = HashMap::new();
    let mut stack = vec![Path::new(root).to_path_buf()];
    let mut count = 0usize;
    while let Some(d) = stack.pop() {
        let dl = format!("{}\\", d.display().to_string().to_lowercase());
        if excluded(&dl) {
            continue;
        }
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                if md.len() >= min_size && count < 300_000 {
                    count += 1;
                    by_size.entry(md.len()).or_default().push(e.path().display().to_string());
                }
            }
        }
        if count % 5_000 == 0 {
            progress(&d.display().to_string());
        }
    }

    let mut groups: Vec<DupGroup> = Vec::new();
    let mut checked = 0usize;
    for (size, files) in by_size.into_iter().filter(|(_, v)| v.len() >= 2) {
        let mut by_part: HashMap<u64, Vec<String>> = HashMap::new();
        for f in files {
            checked += 1;
            if checked % 50 == 0 {
                progress(&format!("сравниваю файлы ({checked})"));
            }
            if let Some(h) = hash_file(&f, Some(1 << 20)) {
                by_part.entry(h).or_default().push(f);
            }
        }
        for (_, cand) in by_part.into_iter().filter(|(_, v)| v.len() >= 2) {
            let mut by_full: HashMap<u64, Vec<String>> = HashMap::new();
            for f in cand {
                if let Some(h) = hash_file(&f, None) {
                    by_full.entry(h).or_default().push(f);
                }
            }
            for (_, g) in by_full.into_iter().filter(|(_, v)| v.len() >= 2) {
                groups.push(DupGroup { size, files: g });
            }
        }
    }
    groups.sort_by_key(|g| Reverse(g.size * (g.files.len() as u64 - 1)));
    groups.truncate(150);
    groups
}

/// Sends files to the Recycle Bin (recoverable). Returns (deleted paths, log lines).
pub fn delete_to_recycle(paths: &[String]) -> (Vec<String>, Vec<String>) {
    if paths.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let list = paths.iter().map(|p| format!("'{}'", p.replace('\'', "''"))).collect::<Vec<_>>().join(",");
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; \
         foreach ($p in @({list})) {{ try {{ [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p, 'OnlyErrorDialogs', 'SendToRecycleBin'); 'OK ' + $p }} \
         catch {{ 'ERR ' + $p + ': ' + $_.Exception.Message }} }}"
    );
    let mut deleted = Vec::new();
    let mut log = Vec::new();
    match sys::ps(&script) {
        Ok(out) => {
            for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if let Some(p) = l.strip_prefix("OK ") {
                    deleted.push(p.to_string());
                } else if let Some(e) = l.strip_prefix("ERR ") {
                    log.push(format!("  не удалось: {e}"));
                }
            }
        }
        Err(e) => log.push(format!("  ошибка запуска PowerShell: {e}")),
    }
    (deleted, log)
}
