use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AwakeMode {
    #[default]
    Off,
    System,
    Display,
}

/// Manages OS sleep/display-dim prevention cleanly on a dedicated thread because Windows
/// `SetThreadExecutionState` is thread-affine. Releases immediately on pause, stop, disable, or drop.
pub struct PowerKeepAwake {
    mode: AwakeMode,
    tx: Option<Sender<Option<AwakeMode>>>,
    thread: Option<JoinHandle<()>>,
}

impl Default for PowerKeepAwake {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerKeepAwake {
    pub fn new() -> Self {
        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel::<Option<AwakeMode>>();
            let thread = thread::Builder::new()
                .name("yt-rs-awake".into())
                .spawn(move || {
                    while let Ok(Some(mode)) = rx.recv() {
                        win_awake::apply(mode);
                    }
                    win_awake::apply(AwakeMode::Off);
                })
                .ok();
            Self {
                mode: AwakeMode::Off,
                tx: thread.is_some().then_some(tx),
                thread,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (mpsc::channel::<()>, thread::Builder::new);
            Self {
                mode: AwakeMode::Off,
                tx: None,
                thread: None,
            }
        }
    }

    pub fn set_mode(&mut self, mode: AwakeMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        if let Some(tx) = &self.tx {
            let _ = tx.send(Some(mode));
        }
    }

    pub fn shutdown(&mut self) {
        self.mode = AwakeMode::Off;
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Some(AwakeMode::Off));
            let _ = tx.send(None);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PowerKeepAwake {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(windows)]
mod win_awake {
    use super::AwakeMode;

    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(flags: u32) -> u32;
    }

    pub fn apply(mode: AwakeMode) {
        let flags = match mode {
            AwakeMode::Off => ES_CONTINUOUS,
            AwakeMode::System => ES_CONTINUOUS | ES_SYSTEM_REQUIRED,
            AwakeMode::Display => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        };
        // SAFETY: Thread-local Win32 execution state flag update; never alters system power plans.
        unsafe {
            SetThreadExecutionState(flags);
        }
    }
}
