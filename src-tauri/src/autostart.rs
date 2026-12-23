//! Starts the app when you sign in, with a Task Scheduler task (no admin
//! needed), and keeps the shortcuts pointing at this program.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output};

const TASK: &str = "Tugas Reminder";
const NO_WINDOW: u32 = 0x0800_0000; // no console flash

fn schtasks(args: &[&str]) -> std::io::Result<Output> {
    Command::new("schtasks").args(args).creation_flags(NO_WINDOW).output()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// None = there is no task, Some(false) = you switched it off in Windows.
pub fn status() -> Option<bool> {
    status_of(TASK)
}

fn status_of(task: &str) -> Option<bool> {
    let out = schtasks(&["/Query", "/TN", task, "/XML"]).ok().filter(|o| o.status.success())?;
    // The XML is the same in every Windows language.
    let xml: String = String::from_utf8_lossy(&out.stdout).chars().filter(|c| *c != '\0').collect();
    let settings = xml.split("<Settings>").nth(1).unwrap_or("");
    Some(!settings.contains("<Enabled>false</Enabled>"))
}

fn xml(exe: &Path) -> String {
    let var = |k| std::env::var(k).unwrap_or_default();
    let user = escape(&format!("{}\\{}", var("USERDOMAIN"), var("USERNAME")));
    let dir = escape(&exe.parent().unwrap_or(exe).to_string_lossy());
    let exe = escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts the Tugas Reminder widget when you sign in.</Description></RegistrationInfo>
  <Triggers>
    <LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId><Delay>PT10S</Delay></LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <WorkingDirectory>{dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>"#
    )
}

pub fn set(on: bool, exe: &Path, data_dir: &Path) -> Result<(), String> {
    set_task(TASK, on, exe, data_dir)
}

fn set_task(task: &str, on: bool, exe: &Path, data_dir: &Path) -> Result<(), String> {
    if !on {
        if status_of(task).is_some() {
            check(schtasks(&["/Delete", "/TN", task, "/F"]))?;
        }
        return Ok(());
    }
    let file = data_dir.join("startup-task.xml");
    let utf16: Vec<u8> = "\u{feff}".encode_utf16().chain(xml(exe).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&file, utf16).map_err(|e| e.to_string())?;
    let r = check(schtasks(&["/Create", "/TN", task, "/XML", &file.to_string_lossy(), "/F"]));
    let _ = std::fs::remove_file(&file);
    r
}

fn check(r: std::io::Result<Output>) -> Result<(), String> {
    let out = r.map_err(|e| format!("schtasks: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!("schtasks: {}", String::from_utf8_lossy(&out.stderr).trim()))
}

/// Creates the Start menu shortcut, and points the ones on your desktop and in
/// the app's folder (if they exist) at this program.
pub fn update_shortcuts(exe: &Path) -> Result<(), String> {
    write_shortcuts(exe, "([Environment]::GetFolderPath('Programs'))", "([Environment]::GetFolderPath('Desktop'))")
}

fn write_shortcuts(exe: &Path, menu: &str, desktop: &str) -> Result<(), String> {
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let dir = exe.parent().unwrap_or(exe);
    let script = format!(
        "$w = New-Object -ComObject WScript.Shell\n\
         $menu = Join-Path {menu} 'Tugas Reminder.lnk'\n\
         $more = @((Join-Path {desktop} 'Tugas Reminder.lnk'), '{dir}\\Tugas Reminder.lnk')\n\
         foreach ($l in @($menu) + @($more | Where-Object {{ Test-Path -LiteralPath $_ }})) {{\n\
           $s = $w.CreateShortcut($l); $s.TargetPath = '{exe}'; $s.Arguments = ''\n\
           $s.WorkingDirectory = '{dir}'; $s.IconLocation = '{exe},0'; $s.Description = 'Tugas Reminder'; $s.Save()\n\
         }}",
        dir = q(dir),
        exe = q(exe)
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    let err = String::from_utf8_lossy(&out.stderr);
    if out.status.success() && err.trim().is_empty() { Ok(()) } else { Err(format!("shortcuts: {}", err.trim())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_characters_in_the_path() {
        let x = xml(Path::new(r"C:\A & B\Tugas.exe"));
        assert!(x.contains(r"<Command>C:\A &amp; B\Tugas.exe</Command>"));
        assert!(x.contains(r"<WorkingDirectory>C:\A &amp; B</WorkingDirectory>"));
    }

    /// Uses the real Task Scheduler, with a task of its own.
    #[test]
    fn makes_and_removes_a_real_task() {
        let task = format!("Tugas Reminder test {}", std::process::id());
        let (exe, dir) = (std::env::current_exe().unwrap(), std::env::temp_dir());
        assert_eq!(status_of(&task), None);
        let made = set_task(&task, true, &exe, &dir);
        let on = status_of(&task);
        let off = schtasks(&["/Change", "/TN", &task, "/DISABLE"]).map(|_| status_of(&task));
        let removed = set_task(&task, false, &exe, &dir);
        assert_eq!((made, on, off.unwrap(), removed), (Ok(()), Some(true), Some(false), Ok(())));
        assert_eq!(status_of(&task), None);
    }

    #[test]
    fn writes_shortcuts_that_point_here() {
        let dir = std::env::temp_dir().join(format!("tugas o'test {}", std::process::id()));
        let (menu, desktop) = (dir.join("menu"), dir.join("desktop"));
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::write(dir.join("Tugas Reminder.lnk"), "").unwrap(); // an old one, next to the exe
        let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "''"));
        write_shortcuts(&dir.join("TugasReminder.exe"), &q(&menu), &q(&desktop)).unwrap();
        for l in [menu.join("Tugas Reminder.lnk"), dir.join("Tugas Reminder.lnk")] {
            let bytes = std::fs::read(&l).unwrap();
            let text: String = bytes.iter().filter(|b| **b != 0).map(|b| *b as char).collect();
            assert!(text.contains("TugasReminder.exe"), "{}", l.display());
        }
        assert!(!desktop.join("Tugas Reminder.lnk").exists()); // there was none, so none is added
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
