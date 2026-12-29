//! Browsers this app starts: they end with it, and their temporary profile is deleted afterwards.
use super::wire::{fail, lock};
use crate::core::{Out, log, paths};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

/// A process this app started. Only the handle counts, so another program that later gets the same number is never touched.
pub struct Process(isize);
impl Drop for Process { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.handle()); } } }

impl Process {
    fn handle(&self) -> HANDLE { HANDLE(self.0 as _) }

    pub fn open(id: u32) -> Option<Process> {
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.ok().map(|handle| Process(handle.0 as isize))
    }

    /// True once it has ended.
    pub fn wait(&self, time: Duration) -> bool { unsafe { WaitForSingleObject(self.handle(), time.as_millis() as u32) == WAIT_OBJECT_0 } }
    pub fn kill(&self) { unsafe { let _ = TerminateProcess(self.handle(), 1); } }

    pub fn program(&self) -> Option<PathBuf> {
        let (mut text, mut length) = ([0u16; 1024], 1024);
        unsafe { QueryFullProcessImageNameW(self.handle(), PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut length) }.ok()?;
        Some(String::from_utf16_lossy(&text[..length as usize]).into())
    }

    /// Ends the process when this app ends, however that happens. Programs it starts are left alone, since one of them can be Roblox.
    pub fn tie(&self) {
        static JOB: OnceLock<isize> = OnceLock::new();
        let job = *JOB.get_or_init(|| unsafe {
            let Ok(job) = CreateJobObjectW(None, None) else { return 0 };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits as *const _ as _, size_of_val(&limits) as u32);
            job.0 as isize
        });
        if job != 0 { unsafe { let _ = AssignProcessToJobObject(HANDLE(job as _), self.handle()); } }
    }
}

/// The process that listens on a port of this PC.
pub fn listener(port: u16) -> Option<Process> {
    let mut size = 0;
    unsafe { GetExtendedTcpTable(None, &mut size, false, 2, TCP_TABLE_OWNER_PID_LISTENER, 0) };
    let mut table = vec![0u32; size as usize / 4 + 1024];
    size = table.len() as u32 * 4;
    if unsafe { GetExtendedTcpTable(Some(table.as_mut_ptr() as _), &mut size, false, 2, TCP_TABLE_OWNER_PID_LISTENER, 0) } != 0 { return None; }

    let count = (table[0] as usize).min((table.len() - 1) / (size_of::<MIB_TCPROW_OWNER_PID>() / 4));
    let rows = unsafe { std::slice::from_raw_parts(table.as_ptr().add(1) as *const MIB_TCPROW_OWNER_PID, count) };
    rows.iter().find(|row| u16::from_be(row.dwLocalPort as u16) == port).and_then(|row| Process::open(row.dwOwningPid))
}

/// A started browser with its temporary profile.
pub struct Running { pub profile: PathBuf, processes: Mutex<Vec<Process>>, cleaned: Mutex<bool> }

impl Running {
    pub fn start(mut command: std::process::Command, profile: PathBuf) -> Out<Arc<Running>> {
        use std::process::Stdio;
        let child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|error| {
            let _ = paths::delete_folder(&profile);
            fail(error)
        })?;
        Ok(Running::adopt(&child, profile))
    }

    pub fn adopt(child: &std::process::Child, profile: PathBuf) -> Arc<Running> {
        let running = Arc::new(Running { profile, processes: Mutex::default(), cleaned: Mutex::new(false) });
        if let Some(process) = Process::open(unsafe { GetProcessId(HANDLE(child.as_raw_handle())) }) { running.add(process); }
        running
    }

    /// Some browsers start through a small program that hands over to the real one.
    pub fn add(&self, process: Process) { process.tie(); lock(&self.processes).push(process); }

    /// True when nothing that was started runs any more.
    pub fn ended(&self) -> bool { lock(&self.processes).iter().all(|process| process.wait(Duration::ZERO)) }

    /// Waits until the browser is gone, ends it if it hangs, and deletes the profile. The second caller only waits for the first.
    pub fn clean(&self, patience: Duration) {
        let mut cleaned = lock(&self.cleaned);
        if *cleaned { return; }
        *cleaned = true;

        let until = std::time::Instant::now() + patience;
        for process in lock(&self.processes).iter() {
            if !process.wait(until.saturating_duration_since(std::time::Instant::now())) { process.kill(); process.wait(Duration::from_secs(5)); }
        }
        remove(&self.profile);
    }
}

/// Child processes keep files open for a moment.
pub fn remove(folder: &Path) {
    for i in 0..40 {
        if paths::delete_folder(folder).is_ok() { return; }
        std::thread::sleep(Duration::from_millis(if i < 20 { 100 } else { 1000 }));
    }
    log::warn("A temporary browser folder could not be deleted");
}

/// A folder for a temporary profile.
pub fn profile(name: &str) -> PathBuf { std::env::temp_dir().join(format!("caliburn-{name}-{}", unique())) }

/// 32 random letters.
pub fn unique() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() { bytes = (std::process::id() as u128 ^ std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos()) << 32).to_le_bytes(); }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
