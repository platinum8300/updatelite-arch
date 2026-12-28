//! Firmware, through fwupd. Only when it is installed.

use serde::Deserialize;

use super::pty::Ctx;
use super::{Change, Item, Phase, Progress, Report};
use crate::sys::Sys;
use crate::t;

#[derive(Deserialize)]
struct Answer {
    #[serde(rename = "Devices", default)]
    devices: Vec<Device>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
struct Device {
    name: String,
    version: String,
    device_id: String,
    releases: Vec<Release>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Release {
    version: String,
}

/// fwupdmgr ends with 2 when there is nothing to do. Any other error is an error, not a list.
pub fn pending(sys: &Sys) -> Result<Vec<Item>, String> {
    // Its own service keeps this fresh. Failing here is not worth a word: what it already knows is
    // still good.
    sys.cmd("fwupdmgr").arg("refresh").capture();
    let o = sys.cmd("fwupdmgr").args(["get-updates", "--json"]).capture();
    match o.code {
        2 => Ok(vec![]),
        0 => read(&o.out),
        _ => Err(o.complaint()),
    }
}

fn read(json: &str) -> Result<Vec<Item>, String> {
    if json.trim().is_empty() {
        return Ok(vec![]);
    }
    let a: Answer = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(a.devices
        .into_iter()
        .filter_map(|d| {
            let new = d.releases.into_iter().next()?.version;
            Some(Item { name: d.name, old: d.version, new, source: d.device_id, selected: true, ..Item::default() })
        })
        .collect())
}

pub fn upgrade(ctx: &mut Ctx, items: &[Item], report: &mut Report) -> Result<(), String> {
    let chosen: Vec<&Item> = items.iter().filter(|i| i.selected).collect();
    if chosen.is_empty() {
        return Ok(());
    }
    let mut failed = Vec::new();
    for i in &chosen {
        ctx.step(i.name.clone());
        ctx.package(Phase::Firmware, &i.name, Progress::Working(0));
        // Without --no-reboot-check it would stop to ask whether to restart right now.
        let mut cmd = ctx.sys.cmd("fwupdmgr").args(["update", "-y", "--no-reboot-check"]);
        if !i.source.is_empty() {
            cmd = cmd.arg(&i.source);
        }
        match ctx.pty(&cmd, |_, _| {}).code {
            0 => {
                ctx.package(Phase::Firmware, &i.name, Progress::Done);
                report.firmware.push(Change { name: i.name.clone(), old: i.old.clone(), new: i.new.clone() });
            }
            2 => ctx.package(Phase::Firmware, &i.name, Progress::Done),
            _ => {
                ctx.package(Phase::Firmware, &i.name, Progress::Failed(String::new()));
                failed.push(i.name.clone());
            }
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    let failed = failed.join(", ");
    Err(t!("Not updated: {failed}", "Sin actualizar: {failed}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let i = read(r#"{"Devices":[{"Name":"UEFI dbx","DeviceId":"abc","Version":"371","Releases":[{"Version":"420"},{"Version":"400"}]},{"Name":"Dock"}]}"#).unwrap();
        assert_eq!(i.len(), 1);
        assert_eq!((i[0].name.as_str(), i[0].old.as_str(), i[0].new.as_str(), i[0].source.as_str()), ("UEFI dbx", "371", "420", "abc"));
        assert_eq!(read("").unwrap().len(), 0);
        assert!(read("Devices with no updates").is_err());
    }
}
