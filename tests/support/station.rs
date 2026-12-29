//! A desktop alone shares WinSta0's clipboard. For clipboard and hotkey tests
//! use a new, non-interactive **station** in a disposable child process.
use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::{
            CWF_CREATE_ONLY, WINSTA_ACCESSCLIPBOARD, WINSTA_ACCESSGLOBALATOMS,
            WINSTA_CREATEDESKTOP, WINSTA_ENUMDESKTOPS, WINSTA_READATTRIBUTES, WSF_VISIBLE,
        },
    },
    core::{HSTRING, PCWSTR},
};

pub struct Station {
    station: HWINSTA,
    desktop: HDESK,
    name: String,
}

fn station_name(station: HWINSTA) -> String {
    unsafe {
        let mut name = [0u16; 128];
        GetUserObjectInformationW(
            HANDLE(station.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        )
        .unwrap();

        pinpix::native::from_wide(&name)
    }
}
impl Station {
    fn new() -> Self {
        // A disposable VM may allow a named station. With a standard token
        // Windows may instead assign a per-logon name.
        // Creation must fail on a name collision. Never attach to an existing station.
        unsafe {
            let old = GetProcessWindowStation().unwrap();
            let create = |name: PCWSTR| {
                CreateWindowStationW(
                    name,
                    CWF_CREATE_ONLY,
                    (WINSTA_CREATEDESKTOP
                        | WINSTA_READATTRIBUTES
                        | WINSTA_ACCESSCLIPBOARD
                        | WINSTA_ACCESSGLOBALATOMS
                        | WINSTA_ENUMDESKTOPS) as u32,
                    None,
                )
            };
            let new_name = HSTRING::from(format!("PinPix-Synthetic-{}", std::process::id()));
            let station = create(PCWSTR(new_name.as_ptr()))
                .or_else(|e| {
                    if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
                        create(PCWSTR::null())
                    } else {
                        Err(e)
                    }
                })
                .expect(
                    "isolated window station unavailable, refusing clipboard and hotkey access",
                );
            assert_ne!(station, old);
            let name = station_name(station);
            assert!(!name.is_empty() && !name.eq_ignore_ascii_case("WinSta0"));
            assert_ne!(
                name.to_ascii_lowercase(),
                station_name(old).to_ascii_lowercase()
            );
            SetProcessWindowStation(station).unwrap();
            let desktop = CreateDesktopW(
                &HSTRING::from("Synthetic"),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x1ff,
                None,
            )
            .unwrap();
            SetThreadDesktop(desktop).unwrap();
            let isolated = Self {
                station,
                desktop,
                name,
            };
            isolated.verify();
            isolated
        }
    }
    pub fn verify(&self) {
        unsafe {
            assert_eq!(GetProcessWindowStation().unwrap(), self.station);
            assert_eq!(
                GetThreadDesktop(GetCurrentThreadId()).unwrap(),
                self.desktop
            );
            let mut flags = USEROBJECTFLAGS::default();
            GetUserObjectInformationW(
                HANDLE(self.station.0),
                UOI_FLAGS,
                Some(std::ptr::from_mut(&mut flags).cast()),
                size_of_val(&flags) as u32,
                None,
            )
            .unwrap();
            assert_eq!(flags.dwFlags & WSF_VISIBLE as u32, 0);
            assert_eq!(station_name(self.station), self.name);
        }
    }
}

pub fn isolated(f: impl FnOnce(&Station)) {
    const MARK: &str = "PINPIX_STATION_TEST";
    let test = thread::current().name().unwrap().to_string();
    if std::env::var(MARK).ok().as_ref() == Some(&test) {
        // These station / desktop handles belong to this disposable process
        // until exit. Never switch back or release the active station early.
        let station = Station::new();
        f(&station);
        station.verify();
        std::fs::write("verified", "ok").unwrap();
        return;
    }
    static EXCLUSIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _lock = EXCLUSIVE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let d = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", &test, "--nocapture"])
        .current_dir(d.path())
        .env(MARK, &test)
        .env("XDG_RUNTIME_DIR", ".");
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "HOME",
        "USERPROFILE",
        "TEMP",
        "TMP",
        "PINPIX_DATA_DIR",
    ] {
        let dir = d.path().join(key);
        std::fs::create_dir_all(&dir).unwrap();
        cmd.env(key, dir);
    }
    let mut child = cmd.spawn().unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "{status}");
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("private station timed out");
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(std::fs::read(d.path().join("verified")).unwrap(), b"ok");
}
