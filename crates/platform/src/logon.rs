//! starting at sign-in as a scheduled task (Explorer gets to its startup entries much later)
use crate::util::text;
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authentication::Identity::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;

/// this account with its computer or domain ("PC\name")
fn account() -> Result<String> {
    let (mut b, mut n) = ([0u16; 256], 256u32);
    if unsafe { GetUserNameExW(NameSamCompatible, Some(PWSTR(b.as_mut_ptr())), &mut n) } {
        Ok(text(&b))
    } else {
        Err(Error::from_thread())
    }
}
/// name of the task (everybody on a computer shares one list)
fn name(app: &str, account: &str) -> String {
    format!("{app} ({})", account.rsplit('\\').next().unwrap_or_default())
}
fn folder() -> Result<ITaskFolder> {
    let none = VARIANT::default();
    unsafe {
        // Whoever installs or uninstalls may not have set up COM
        CoIncrementMTAUsage()?;
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        s.Connect(&none, &none, &none, &none)?;
        s.GetFolder(&BSTR::from("\\"))
    }
}

/// the task in the words of the scheduler, with what differs from its defaults:
/// no time limit, battery or not, and not in the background (priority 7)
fn describe(account: &str, exe: &str, about: &str) -> String {
    let [account, exe, about] = [account, exe, about].map(|t| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>{about}</Description></RegistrationInfo>
<Triggers><LogonTrigger><UserId>{account}</UserId></LogonTrigger></Triggers>
<Principals><Principal id="user"><UserId>{account}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings>
<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
<Priority>4</Priority>
</Settings>
<Actions Context="user"><Exec><Command>"{exe}"</Command></Exec></Actions>
</Task>"#
    )
}

/// whether the task is there and switched on
pub fn on(app: &str) -> bool {
    let task = || unsafe { folder()?.GetTask(&BSTR::from(name(app, &account()?)))?.Enabled() };
    task().is_ok_and(|on| on.as_bool())
}
/// what the task starts, if it is there and switched on
pub fn program(app: &str) -> Option<String> {
    let task = || unsafe {
        let (task, mut path) = (folder()?.GetTask(&BSTR::from(name(app, &account()?)))?, BSTR::new());
        task.Definition()?.Actions()?.get_Item(1)?.cast::<IExecAction>()?.Path(&mut path)?;
        Ok::<_, Error>(task.Enabled()?.as_bool().then(|| path.to_string()))
    };
    task().ok().flatten()
}
/// start this program whenever the user signs in (replaces an earlier task, needs no administrator)
pub fn add(app: &str, exe: &Path, about: &str) -> Result<()> {
    let (account, none) = (account()?, VARIANT::default());
    let task = describe(&account, &exe.to_string_lossy(), about);
    unsafe { folder()?.RegisterTask(&BSTR::from(name(app, &account)), &BSTR::from(task), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none)? };
    Ok(())
}
/// take the task away (none is fine)
pub fn remove(app: &str) -> Result<()> {
    match unsafe { folder()?.DeleteTask(&BSTR::from(name(app, &account()?)), 0) } {
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_belongs_to_one_user_and_is_never_ended() {
        let t = describe(r"PC\Tom & Ann", r"C:\R&D\smooth.exe", "A <new> shell");
        assert_eq!(t.matches(r"<UserId>PC\Tom &amp; Ann</UserId>").count(), 2, "the trigger and the rights: {t}");
        assert!(t.contains(r#"<Command>"C:\R&amp;D\smooth.exe"</Command>"#) && t.contains("A &lt;new&gt; shell"));
        assert!(t.contains("LeastPrivilege") && t.contains("PT0S"), "no administrator, no time limit");
        assert_eq!(name("Smooth", r"PC\Tom & Ann"), "Smooth (Tom & Ann)");
    }
    #[test]
    #[ignore = "registers a task of this user for a moment"]
    fn a_task_comes_and_goes() {
        // Without setting up COM here, because uninstalling does not either
        let app = format!("Smooth test {}", std::process::id());
        assert!(!on(&app));
        remove(&app).expect("nothing to take away is fine");
        let added = add(&app, &std::env::current_exe().unwrap(), "A <test> & more").and_then(|()| add(&app, Path::new(r"C:\R&D\none.exe"), "again"));
        let (there, program) = (on(&app), super::program(&app));
        let removed = remove(&app);
        assert!(added.is_ok() && there && removed.is_ok(), "{added:?}, on: {there}, {removed:?}");
        assert_eq!(program.as_deref(), Some(r#""C:\R&D\none.exe""#));
        assert!(!on(&app) && super::program(&app).is_none());
    }
}
