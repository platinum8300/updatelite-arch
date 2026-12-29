//! A whole run, from the first phase to the report.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;

use chrono::Local;

use super::pty::Ctx;
use super::{
    Event, Phase, Preview, Report, Status, aur, cleanup, firmware, flatpak, localdb, news, pacman, pacnew, prefer, reboot, services,
};
use crate::config::Config;
use crate::history;
use crate::sys::Sys;
use crate::t;

/// Only one at a time. The system lets go of it when the program ends, however it ends.
pub struct Lock(File);

/// Closing the file is not enough: a program that is starting has a copy of it for a moment.
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Lock {
    pub fn take(sys: &Sys) -> Option<Lock> {
        std::fs::create_dir_all(&sys.state).ok()?;
        let f = File::create(sys.state.join("lock")).ok()?;
        f.try_lock().ok()?;
        Some(Lock(f))
    }
}

/// Does what the preview says and tells it through `tx`. `attended` is whether there is a person
/// to answer questions. With `stop`, the current phase ends and the rest are not started.
pub fn all(
    sys: Sys,
    cfg: Config,
    preview: &Preview,
    services_too: bool,
    tx: Sender<Event>,
    stop: Arc<AtomicBool>,
    attended: bool,
) -> Option<Report> {
    let Some(_lock) = Lock::take(&sys) else {
        let _ = tx.send(Event::Refused(t!("updateLITE is already running", "updateLITE ya está en marcha")));
        return None;
    };
    if let Some(why) = pacman::locked(&sys) {
        let _ = tx.send(Event::Refused(why));
        return None;
    }
    let mut ctx = Ctx::new(sys, cfg, tx, stop, attended);
    if !ctx.unlock() {
        ctx.emit(Event::Refused(t!("sudo did not accept the password", "sudo no ha aceptado la contraseña")));
        return None;
    }
    let mut r = Report::new();
    cleanup::old_logs(&ctx.sys);
    r.log = ctx.sys.logs().join(format!("{}.log", r.start.format("%Y-%m-%d_%H-%M-%S")));
    match std::fs::create_dir_all(ctx.sys.logs()).and_then(|()| File::create(&r.log)) {
        Ok(f) => ctx.log_to(f),
        Err(e) => r.notes.push(format!("{}: {e}", r.log.display())),
    }
    news::mark_read(&ctx.sys, &preview.news);

    let mut upgraded = true;
    let installed = localdb::installed(&ctx.sys);
    for &phase in &preview.phases {
        let mut skip = None;
        if ctx.stopping() && phase != Phase::Checks {
            r.stopped = true;
            skip = Some(t!("you stopped the update", "has parado la actualización"));
        } else if preview.off.contains(&phase) {
            skip = Some(t!("left out this time", "excluida esta vez"));
        } else if phase == Phase::Aur && !upgraded {
            // The databases are new and the system is not: building now would bring dependencies
            // from the new state, which is a partial upgrade.
            skip = Some(t!("because the system was not upgraded", "porque el sistema no se actualizó"));
        }
        if let Some(why) = skip {
            // A system that was not upgraded, for whatever reason, is not cleaned as if it were.
            upgraded &= phase != Phase::Repos;
            finish(&ctx, &mut r, phase, Status::Skipped(why));
            continue;
        }
        ctx.phase(phase, Status::Running);
        ctx.say(&phase.name());
        let result = match phase {
            Phase::Repos => {
                let leave: Vec<String> =
                    preview.repos.iter().filter(|i| !i.selected && i.instead.is_none()).map(|i| i.name.clone()).collect();
                let more = preview.repos.iter().filter(|i| i.selected && i.instead.is_some()).count();
                let x = pacman::upgrade(&mut ctx, &leave, more, &mut r);
                upgraded = x.is_ok();
                if upgraded {
                    prefer::run(&mut ctx, &preview.repos, &installed, &mut r);
                }
                x
            }
            Phase::Aur => aur::upgrade(&mut ctx, &preview.aur, &installed, &mut r),
            Phase::Flatpak => flatpak::upgrade(&mut ctx, &preview.flatpak, &mut r),
            Phase::Firmware => firmware::upgrade(&mut ctx, &preview.firmware, &mut r),
            Phase::Cleanup => cleanup::run(&mut ctx, preview, upgraded, &mut r),
            Phase::Checks => {
                look_around(&ctx, services_too, &mut r);
                Ok(())
            }
        };
        finish(&ctx, &mut r, phase, result.map_or_else(Status::Failed, |()| Status::Done));
    }
    r.notes.append(&mut ctx.notes);
    r.end = Local::now();
    if let Err(e) = history::add(&ctx.sys, &r) {
        r.notes.push(t!("The history could not be saved: {e}", "No se pudo guardar el historial: {e}"));
    }
    ctx.emit(Event::Finished(Box::new(r.clone())));
    Some(r)
}

fn finish(ctx: &Ctx, r: &mut Report, phase: Phase, s: Status) {
    ctx.phase(phase, s.clone());
    r.phases.push((phase, s));
}

/// The state things are left in.
fn look_around(ctx: &Ctx, services_too: bool, r: &mut Report) {
    if services_too {
        ctx.step(t!("looking at the services", "mirando los servicios"));
        r.services = services::failed(&ctx.sys);
    }
    ctx.step(t!("looking at the kernel in use", "mirando el kernel en uso"));
    let printed = log_of(&r.log);
    r.reboot.extend(reboot::reasons(&ctx.sys, &ctx.cfg, &printed));
    for what in pacman::broken_steps(&printed) {
        r.notes.push(t!(
            "This step failed, look at the log before restarting: {what}",
            "Este paso ha fallado, mira el registro antes de reiniciar: {what}"
        ));
    }
    r.pacnew = pacnew::pending(&ctx.sys).map_or(0, |p| p.len());
}

/// What was printed in this run, without the lines updateLITE adds.
fn log_of(path: &Path) -> Vec<String> {
    let text = std::fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&text).lines().filter(|l| !l.starts_with('▸')).map(Into::into).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_ends_with_its_owner() {
        let dir = tempfile::tempdir().unwrap();
        let sys = Sys { state: dir.path().into(), ..Sys::real() };
        let lock = Lock::take(&sys).unwrap();
        assert!(Lock::take(&sys).is_none());
        // A program that starts right now has a copy of the file for a moment.
        let copy = lock.0.try_clone().unwrap();
        drop(lock);
        assert!(Lock::take(&sys).is_some());
        drop(copy);
    }
}
