use slint::ComponentHandle;
use std::{
    cell::RefCell,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Device(Child);

impl Drop for Device {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(path: &Path) -> std::io::Result<Command> {
    if !path.is_absolute() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut cmd = Command::new(path);
    cmd.args(["--device-name", "Hover", "--integrator-name", "Hover"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}

// The timer owns only the process it started. Never stop another Connect client.
pub fn watch(ui: &super::Player) -> Option<slint::Timer> {
    let path = std::env::var_os("HOVER_SOLOIST")?;
    if path.is_empty() {
        return None;
    }
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    let state = RefCell::new(None::<std::io::Result<Device>>);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(1),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            if ui.get_setup() {
                *state = None;
                ui.set_local_hint("".into());
                return;
            }
            let result = state.get_or_insert_with(|| {
                command(Path::new(&path))
                    .and_then(|mut cmd| cmd.spawn())
                    .map(Device)
            });
            if let Ok(device) = result {
                match device.0.try_wait() {
                    Ok(None) => {
                        ui.set_local_hint("Choisis Hover dans Spotify".into());
                        return;
                    }
                    _ => *result = Err(std::io::Error::other("Soloist stopped")),
                }
            }
            ui.set_local_hint("Soloist indisponible".into());
        },
    );
    Some(timer)
}

#[test]
fn explicit_path_only() {
    assert!(command(Path::new("soloist")).is_err());
    let cmd = command(&std::env::current_exe().unwrap()).unwrap();
    assert!(
        cmd.get_args()
            .eq(["--device-name", "Hover", "--integrator-name", "Hover"])
    );
}

#[test]
fn stops_owned_child() {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "soloist::idle_child", "--ignored"]);
    let mut device = Device(cmd.spawn().unwrap());
    assert!(device.0.try_wait().unwrap().is_none());
    drop(device);
}

#[test]
#[ignore]
fn idle_child() {
    std::thread::sleep(Duration::from_secs(5));
}
