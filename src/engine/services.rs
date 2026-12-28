//! Services that failed, the system's and the user's own.

use crate::sys::Sys;
use crate::t;

pub fn failed(sys: &Sys) -> Vec<String> {
    let list = |user: bool| {
        let mut cmd = sys.cmd("systemctl");
        if user {
            cmd = cmd.arg("--user");
        }
        let out = cmd.args(["--failed", "--no-legend", "--plain", "--no-pager"]).capture().out;
        out.lines()
            .filter_map(|l| l.split_whitespace().next())
            .map(|u| if user { t!("{u} (user)", "{u} (de usuario)") } else { u.to_string() })
            .collect::<Vec<_>>()
    };
    let mut all = list(false);
    all.extend(list(true));
    all
}
