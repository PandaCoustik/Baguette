use crate::store::App;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Command, Stdio},
};

fn hidden(path: &std::path::Path) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

pub fn request(app: &App) -> Result<Value> {
    schedule(app, false, || Ok(()), || {})
}

pub fn request_change(app: &App, stage: impl FnOnce() -> Result<()>, undo: impl FnOnce()) -> Result<Value> {
    schedule(app, true, stage, undo)
}

fn schedule(app: &App, exclusive:bool, stage:impl FnOnce() -> Result<()>, undo:impl FnOnce()) -> Result<Value> {
    let mut outcome = Ok(());
    app.restart.send_if_modified(|scheduled| {
        if *scheduled {
            if exclusive {outcome=Err(anyhow::anyhow!("Un redémarrage est déjà prévu"));}
            return false;
        }
        outcome = stage().and_then(|_| prepare().inspect_err(|_|undo()));
        *scheduled = outcome.is_ok();
        *scheduled
    });
    outcome?;
    Ok(json!({"scheduled":true,"instance":app.instance.to_string()}))
}

fn prepare() -> Result<()> {
    let exe = std::env::current_exe()?;
    let helper = exe.with_extension("restart-helper.exe");
    for attempt in 0..20 {
        match fs::copy(&exe, &helper) {
            Ok(_) => break,
            Err(e) if attempt < 19 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            Err(e) => return Err(e).context("Préparation de la relève du bot"),
        }
    }
    let child = hidden(&helper)
        .arg("--restart-helper")
        .arg(&exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // The pipe closes when this process exits, after HTTP requests have drained.
    std::mem::forget(child);
    Ok(())
}

pub fn handoff() -> Result<()> {
    let exe = PathBuf::from(std::env::args_os().nth(2).context("Exécutable manquant")?);
    ensure!(
        exe.with_extension("restart-helper.exe") == std::env::current_exe()?,
        "Relève invalide"
    );
    std::io::stdin().read_to_end(&mut Vec::new())?;
    let staged = exe.with_extension("next.exe");
    if !staged.exists() {
        hidden(&exe).spawn()?;
        return Ok(());
    }
    let backup = exe.with_extension("previous.exe");
    let path=crate::data_dir().join("bot.sqlite3");
    let recovery=path.with_file_name(format!("avant-mise-a-jour-{}.sqlite3",uuid::Uuid::new_v4()));
    if let Err(error)=crate::backup::recovery_database(&path,&recovery) {
        eprintln!("Sauvegarde avant mise à jour impossible : {error}");
        let _=fs::remove_file(&recovery);
        let _=fs::rename(&staged,exe.with_extension("rejected.exe"));
        hidden(&exe).spawn()?;
        return Ok(());
    }
    // Windows can retain the executable mapping briefly after closing the pipe.
    for attempt in 0..50 {
        match fs::rename(&exe, &backup) {
            Ok(()) => break,
            Err(_) if attempt < 49 => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => {
                let _=fs::remove_file(&recovery);
                let _=fs::rename(&staged,exe.with_extension("rejected.exe"));
                hidden(&exe).spawn()?;
                return Ok(());
            }
        }
    }
    if fs::rename(&staged, &exe).is_ok() {
        if start_and_wait_ready(&exe) {
            let _=fs::remove_file(&recovery);
            return Ok(());
        }
        fs::rename(&exe,exe.with_extension("rejected.exe"))?;
        crate::backup::recovery_database(&recovery,&path)?;
    }
    let _=fs::remove_file(&recovery);
    fs::rename(&backup, &exe)?;
    hidden(&exe).spawn()?;
    Ok(())
}

fn start_and_wait_ready(exe:&std::path::Path) -> bool {
    let Ok(mut child)=hidden(exe).arg("--update-readiness").stdout(Stdio::piped()).spawn() else {return false;};
    let stdout=child.stdout.take().unwrap();
    let (send,recv)=std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(|line|line.ok()) {
            if line=="BAGUETTE_READY" {let _=send.send(());}
        }
    });
    if recv.recv_timeout(std::time::Duration::from_secs(30)).is_ok() {return true;}
    let _=child.kill();
    let _=child.wait();
    false
}
