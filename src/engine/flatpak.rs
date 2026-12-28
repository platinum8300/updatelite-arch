//! Flatpak applications.

use super::pty::Ctx;
use super::{Change, Item, Phase, Progress, Report};
use crate::sys::Sys;
use crate::t;

pub fn pending(sys: &Sys) -> Result<Vec<Item>, String> {
    // The default columns vary between versions.
    let o = sys.cmd("flatpak").args(["remote-ls", "--updates", "--columns=name,application,version"]).capture();
    if !o.ok() {
        return Err(o.complaint());
    }
    let mut items: Vec<Item> = o.out.lines().filter_map(read).collect();
    if !items.is_empty() {
        let now = sys.cmd("flatpak").args(["list", "--columns=application,version"]).capture().out;
        items.iter_mut().for_each(|i| i.old = installed(&now, &i.source, &i.new));
    }
    Ok(items)
}

/// The version in use. Empty when it is unknown, or when only the build changes and not the number.
fn installed(list: &str, id: &str, new: &str) -> String {
    let old = list.lines().filter_map(|l| l.split_once('\t')).find(|(i, _)| i.trim() == id).map_or("", |(_, v)| v.trim());
    if old == new { String::new() } else { old.into() }
}

fn read(line: &str) -> Option<Item> {
    let mut f = line.split('\t').map(str::trim);
    let (name, id, new) = (f.next()?, f.next()?, f.next().unwrap_or(""));
    (!id.is_empty()).then(|| Item {
        name: if name.is_empty() { id } else { name }.into(),
        new: new.into(),
        source: id.into(),
        selected: true,
        ..Item::default()
    })
}

pub fn upgrade(ctx: &mut Ctx, items: &[Item], report: &mut Report) -> Result<(), String> {
    let chosen: Vec<&Item> = items.iter().filter(|i| i.selected).collect();
    if chosen.is_empty() {
        return Ok(());
    }
    chosen.iter().for_each(|i| ctx.package(Phase::Flatpak, &i.name, Progress::Working(0)));
    let mut cmd = ctx.sys.cmd("flatpak").args(["update", "-y", "--noninteractive"]);
    // Naming them is only needed to leave some out. Without names it also brings their runtimes.
    if chosen.len() < items.len() {
        cmd = cmd.args(chosen.iter().map(|i| &i.source));
    }
    let end = ctx.pty(&cmd, |_, _| {});
    // Some may have been updated before the failure: what is no longer pending, is done.
    let left = if end.ok() { Some(vec![]) } else { pending(&ctx.sys).ok() };
    let mut bad = 0;
    for i in chosen {
        if left.as_ref().is_some_and(|l| !l.iter().any(|x| x.source == i.source)) {
            ctx.package(Phase::Flatpak, &i.name, Progress::Done);
            report.flatpak.push(Change { name: i.name.clone(), old: i.old.clone(), new: i.new.clone() });
        } else {
            bad += 1;
            ctx.package(Phase::Flatpak, &i.name, Progress::Failed(String::new()));
        }
    }
    if end.ok() {
        Ok(())
    } else {
        Err(if bad > 0 {
            t!("Some applications were not updated", "Algunas aplicaciones no se han actualizado")
        } else {
            t!("flatpak ended with an error", "flatpak ha terminado con un error")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let i = read("Firefox\torg.mozilla.firefox\t140.0").unwrap();
        assert_eq!((i.name.as_str(), i.source.as_str(), i.new.as_str()), ("Firefox", "org.mozilla.firefox", "140.0"));
        assert_eq!(read("\torg.gnome.Platform\t").unwrap().name, "org.gnome.Platform");
        assert_eq!(read(""), None);
        let now = "org.gnome.Platform\t\norg.mozilla.firefox\t139.0\n";
        assert_eq!(
            (installed(now, "org.mozilla.firefox", "140.0"), installed(now, "org.mozilla.firefox", "139.0"), installed(now, "x", "1")),
            ("139.0".into(), String::new(), String::new())
        );
    }
}
