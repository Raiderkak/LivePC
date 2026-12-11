//! State, commands and messages of the "extra tools" tabs (journal, disk analyzer, updates,
//! game mode, health, security, processes, settings). Handlers live in tools_handle.rs.

use crate::analyzer::{BigFile, DupGroup, Node};
use crate::health::{Battery, DiskHealth};
use crate::security::Check;
use crate::winget::Upgrade;
use crate::{analyzer, gamemode, history, schedule};

pub struct ToolsState {
    // journal
    pub history: Vec<history::Entry>,
    pub history_loaded: bool,
    // disk analyzer
    pub an_mode: u8, // 0 folders, 1 biggest files, 2 duplicates
    pub an_path: String,
    pub an_entries: Vec<Node>,
    pub an_scanned: bool,
    pub big_files: Vec<BigFile>,
    pub big_scanned: bool,
    pub dup_groups: Vec<DupGroup>,
    pub dup_sel: Vec<Vec<bool>>,
    pub dup_scanned: bool,
    pub drives: Vec<String>,
    // program updates
    pub upd: Vec<Upgrade>,
    pub upd_sel: Vec<bool>,
    pub upd_scanned: bool,
    pub upd_err: Option<String>,
    // game mode
    pub game: gamemode::GameState,
    pub game_sel: Vec<bool>,
    // health & security
    pub disks: Vec<DiskHealth>,
    pub battery: Option<Battery>,
    pub health_loaded: bool,
    pub sec: Vec<Check>,
    pub sec_loaded: bool,
    // processes
    pub proc_filter: String,
    pub proc_sort: u8, // 0 cpu, 1 ram, 2 gpu
    // app settings
    pub ac_day: usize,
    pub ac_hour: u32,
    pub autoclean_on: bool,
    pub autostart_on: bool,
}

#[derive(Clone)]
pub enum ToolCmd {
    HistoryRefresh,
    HistoryUndo(usize),
    HistoryClear,
    AnScan,
    AnEnter(String),
    AnUp,
    BigScan,
    DupScan,
    DupDelete,
    Reveal(String),
    UpdScan,
    UpdRun,
    UpdSelect(bool),
    GameOn,
    GameOff,
    HealthScan,
    Sfc,
    Dism,
    SecScan,
    KillProc(String),
    LowerProc(String),
    AutoCleanSet,
    AutoCleanRemove,
    AutostartSet(bool),
    ExportReport,
}

impl ToolCmd {
    /// Quick, non-blocking commands that may run while a background job is busy.
    pub fn ui_only(&self) -> bool {
        matches!(
            self,
            ToolCmd::HistoryRefresh
                | ToolCmd::HistoryClear
                | ToolCmd::UpdSelect(_)
                | ToolCmd::Reveal(_)
                | ToolCmd::KillProc(_)
                | ToolCmd::LowerProc(_)
                | ToolCmd::AutoCleanSet
                | ToolCmd::AutoCleanRemove
                | ToolCmd::AutostartSet(_)
                | ToolCmd::ExportReport
        )
    }
}

pub enum ToolMsg {
    AnList(String, Vec<Node>),
    BigFiles(Vec<BigFile>),
    Dups(Vec<DupGroup>),
    DupRemoved(Vec<String>),
    Upd(Result<Vec<Upgrade>, String>),
    Game(gamemode::GameState),
    Disks(Vec<DiskHealth>, Option<Battery>),
    Sec(Vec<Check>),
}

impl ToolsState {
    pub fn new() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        ToolsState {
            history: Vec::new(),
            history_loaded: false,
            an_mode: 0,
            an_path: home,
            an_entries: Vec::new(),
            an_scanned: false,
            big_files: Vec::new(),
            big_scanned: false,
            dup_groups: Vec::new(),
            dup_sel: Vec::new(),
            dup_scanned: false,
            drives: analyzer::drives(),
            upd: Vec::new(),
            upd_sel: Vec::new(),
            upd_scanned: false,
            upd_err: None,
            game: gamemode::load(),
            // by default everything except the printer service is paused during a game
            game_sel: gamemode::SERVICES.iter().map(|(n, _)| *n != "Spooler").collect(),
            disks: Vec::new(),
            battery: None,
            health_loaded: false,
            sec: Vec::new(),
            sec_loaded: false,
            proc_filter: String::new(),
            proc_sort: 0,
            ac_day: 6,
            ac_hour: 12,
            autoclean_on: schedule::autoclean_enabled(),
            autostart_on: schedule::autostart_enabled(),
        }
    }

    pub fn apply(&mut self, m: ToolMsg) {
        match m {
            ToolMsg::AnList(path, v) => {
                self.an_path = path;
                self.an_entries = v;
                self.an_scanned = true;
            }
            ToolMsg::BigFiles(v) => {
                self.big_files = v;
                self.big_scanned = true;
            }
            ToolMsg::Dups(v) => {
                // by default keep the first file of every group and mark the other copies
                self.dup_sel = v.iter().map(|g| (0..g.files.len()).map(|i| i > 0).collect()).collect();
                self.dup_groups = v;
                self.dup_scanned = true;
            }
            ToolMsg::DupRemoved(paths) => {
                let mut groups = Vec::new();
                for mut g in std::mem::take(&mut self.dup_groups) {
                    g.files.retain(|f| !paths.contains(f));
                    if g.files.len() >= 2 {
                        groups.push(g);
                    }
                }
                self.dup_sel = groups.iter().map(|g| (0..g.files.len()).map(|i| i > 0).collect()).collect();
                self.dup_groups = groups;
            }
            ToolMsg::Upd(r) => {
                self.upd_scanned = true;
                match r {
                    Ok(v) => {
                        self.upd_sel = vec![false; v.len()];
                        self.upd = v;
                        self.upd_err = None;
                    }
                    Err(e) => {
                        self.upd.clear();
                        self.upd_sel.clear();
                        self.upd_err = Some(e);
                    }
                }
            }
            ToolMsg::Game(g) => self.game = g,
            ToolMsg::Disks(d, b) => {
                self.disks = d;
                self.battery = b;
                self.health_loaded = true;
            }
            ToolMsg::Sec(c) => {
                self.sec = c;
                self.sec_loaded = true;
            }
        }
    }
}
