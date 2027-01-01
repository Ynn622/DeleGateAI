//! Tell the hub at once when a hook leaves a file, instead of after the next look.
//! Only a shortcut: the hub also looks regularly, so a missed change just takes longer.
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Notify;

/// Watching ends some seconds after the returned value is dropped.
#[cfg(target_os = "macos")]
pub fn folders(dirs: Vec<PathBuf>) -> Arc<Notify> {
    use std::{
        fs::{File, OpenOptions},
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::OpenOptionsExt,
        },
        ptr::null,
    };
    let wake = Arc::new(Notify::new());
    let weak = Arc::downgrade(&wake);
    std::thread::spawn(move || {
        let queue = unsafe { libc::kqueue() };
        if queue < 0 {
            return;
        }
        // Closes the queue at the end.
        let queue = unsafe { File::from_raw_fd(queue) };
        let mut open: Vec<Option<File>> = dirs.iter().map(|_| None).collect();
        while weak.strong_count() > 0 {
            for (n, dir) in dirs.iter().enumerate() {
                if open[n].is_some() {
                    continue;
                }
                // Not there yet, or replaced by a new folder of the same name.
                let Ok(file) = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_EVTONLY)
                    .open(dir)
                else {
                    continue;
                };
                let change = libc::kevent {
                    ident: file.as_raw_fd() as usize,
                    filter: libc::EVFILT_VNODE,
                    flags: libc::EV_ADD | libc::EV_CLEAR,
                    fflags: libc::NOTE_WRITE | libc::NOTE_DELETE | libc::NOTE_RENAME,
                    data: 0,
                    udata: n as *mut libc::c_void,
                };
                let added = unsafe {
                    libc::kevent(
                        queue.as_raw_fd(),
                        &change,
                        1,
                        std::ptr::null_mut(),
                        0,
                        null(),
                    )
                };
                if added == 0 {
                    open[n] = Some(file);
                    // Something may have arrived before the watch began.
                    if let Some(wake) = weak.upgrade() {
                        wake.notify_one()
                    }
                }
            }
            let limit = libc::timespec {
                tv_sec: 2,
                tv_nsec: 0,
            };
            let mut event: libc::kevent = unsafe { std::mem::zeroed() };
            let found =
                unsafe { libc::kevent(queue.as_raw_fd(), null(), 0, &mut event, 1, &limit) };
            if found < 0 {
                // Never spin if something is wrong with the queue.
                std::thread::sleep(std::time::Duration::from_secs(1));
                continue;
            }
            if found == 0 {
                continue;
            }
            if event.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME) != 0 {
                open[event.udata as usize] = None
            }
            if let Some(wake) = weak.upgrade() {
                wake.notify_one()
            }
        }
    });
    wake
}
#[cfg(not(target_os = "macos"))]
pub fn folders(_: Vec<PathBuf>) -> Arc<Notify> {
    Arc::new(Notify::new())
}
