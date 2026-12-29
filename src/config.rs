//! `config.toml`, and bringing over the settings of the Bash version.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::sys::{Sys, write_whole};
use crate::t;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub modules: Modules,
    pub pacman: Pacman,
    pub aur: Aur,
    pub cleanup: Cleanup,
    pub interface: Interface,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modules {
    pub pacman: bool,
    pub aur: bool,
    pub flatpak: bool,
    pub firmware: bool,
    pub cleanup: bool,
    pub news: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pacman {
    pub critical: Vec<String>,
    pub accept_renames: bool,
    pub prefer_repos: bool,
    pub dep_mismatch_holds: Vec<String>,
    pub rank_mirrors: bool,
    pub mirrors_max_days: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aur {
    pub skip: Vec<String>,
    pub keep: Vec<String>,
    pub review: bool,
    pub trust: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cleanup {
    pub orphans: bool,
    pub keep_orphans: Vec<String>,
    pub cache: bool,
    pub cache_versions: u32,
    pub journal: bool,
    pub journal_days: u32,
    pub user_caches: bool,
    pub pip: bool,
    pub uv: bool,
    pub aur_builds: bool,
    pub thumbnails: bool,
    pub user_cache_days: u32,
    pub user_cache_min_mb: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    pub language: String,
    pub countdown: u32,
    pub animation: bool,
    pub phrases: bool,
    pub color: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Modules { pacman: true, aur: true, flatpak: true, firmware: true, cleanup: true, news: true }
    }
}

impl Default for Pacman {
    fn default() -> Self {
        let critical = "linux linux-cachyos linux-cachyos-bore linux-cachyos-lts linux-zen linux-lts systemd glibc gcc-libs linux-firmware mesa fwupd intel-ucode amd-ucode nvidia nvidia-utils nvidia-open dkms";
        Pacman {
            critical: words(critical),
            accept_renames: true,
            prefer_repos: false,
            dep_mismatch_holds: vec![],
            rank_mirrors: true,
            mirrors_max_days: 10,
        }
    }
}

impl Default for Aur {
    fn default() -> Self {
        Aur { skip: vec![], keep: vec![], review: true, trust: vec![] }
    }
}

impl Default for Cleanup {
    fn default() -> Self {
        Cleanup {
            orphans: true,
            keep_orphans: vec![],
            cache: true,
            cache_versions: 2,
            journal: true,
            journal_days: 7,
            user_caches: true,
            pip: true,
            uv: true,
            aur_builds: true,
            thumbnails: true,
            user_cache_days: 30,
            user_cache_min_mb: 500,
        }
    }
}

impl Default for Interface {
    fn default() -> Self {
        Interface { language: "auto".into(), countdown: 5, animation: true, phrases: true, color: true }
    }
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(Into::into).collect()
}

/// The configuration, and what the user should know about it.
#[derive(Debug, Default)]
pub struct Loaded {
    pub config: Config,
    pub notices: Vec<String>,
}

impl Config {
    pub fn path(sys: &Sys) -> PathBuf {
        sys.config.join("config.toml")
    }

    /// Reads `config.toml`. The first time, it is written from the old `config` file if there is
    /// one. `var` gives the settings passed in the environment, which win for this run.
    ///
    /// A file that cannot be understood is an error and not a reason to use the defaults: they
    /// could remove orphans the user asked to keep.
    pub fn load(sys: &Sys, var: impl Fn(&str) -> Option<String>) -> Result<Loaded> {
        let path = Config::path(sys);
        let old = sys.config.join("config");
        let mut l = match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text).with_context(|| sys.short(&path))?,
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => bail!("{}: {e}", sys.short(&path)),
            Err(_) => match std::fs::read_to_string(&old) {
                Ok(text) => {
                    let mut l = import(&text);
                    add_running_kernel(sys, &mut l.config);
                    write_whole(&path, &l.config.render()).with_context(|| sys.short(&path))?;
                    let (from, to) = (sys.short(&old), sys.short(&path));
                    l.notices.insert(
                        0,
                        t!(
                            "Your settings were copied from {from} to {to}. The old file is untouched and no longer read.",
                            "Tus ajustes se han copiado de {from} a {to}. El fichero antiguo sigue igual y ya no se lee."
                        ),
                    );
                    l
                }
                Err(_) => Loaded::default(),
            },
        };
        for key in OLD_KEYS {
            if let Some(value) = var(key) {
                let _ = set_old(&mut l.config, key, &value);
            }
        }
        Ok(l)
    }

    pub fn parse(text: &str) -> Result<Loaded> {
        let table: toml::Table = text.parse().context(t!("not valid TOML", "no es TOML válido"))?;
        let known = toml::Table::try_from(Config::default())?;
        let mut notices = Vec::new();
        for (section, value) in &table {
            match (known.get(section), value) {
                (Some(toml::Value::Table(k)), toml::Value::Table(v)) => {
                    notices.extend(v.keys().filter(|x| !k.contains_key(*x)).map(|x| unknown(&format!("{section}.{x}"))))
                }
                (Some(_), _) => {}
                (None, _) => notices.push(unknown(section)),
            }
        }
        Ok(Loaded { config: toml::Value::Table(table).try_into()?, notices })
    }

    /// Writes the default file, unless there is one.
    pub fn create(sys: &Sys) -> Result<Option<PathBuf>> {
        let path = Config::path(sys);
        if path.exists() {
            return Ok(None);
        }
        write_whole(&path, &Config::default().render())?;
        Ok(Some(path))
    }

    /// The file with every setting explained.
    pub fn render(&self) -> String {
        let list = |v: &[String]| toml::Value::from(v.to_vec()).to_string();
        let Config { modules: m, pacman: p, aur: a, cleanup: c, interface: i } = self;
        format!(
            r##"# updateLITE configuration. Every setting is optional: what is missing keeps its default.

[modules]
pacman = {}
aur = {}
flatpak = {}
# Only when fwupd is installed
firmware = {}
cleanup = {}
# Arch Linux news published since the last upgrade
news = {}

[pacman]
# Packages that call for a restart when they change. A conflict over one of them is always asked
critical = {}
# Accept a conflict by itself when it is only a rename: the new package declares that it replaces
# and provides the installed one. Any other conflict is asked
accept_renames = {}
# When a package came from the AUR and the repositories have it too, change it for theirs, even if it
# is older or has another name: rustdesk-bin for rustdesk. chaotic-aur counts as the AUR
prefer_repos = {}
# "package:dependency" pairs to hold back while the package pins another version of the dependency
dep_mismatch_holds = {}
# Rank the mirrors with cachyos-rate-mirrors when the list is older than this many days
rank_mirrors = {}
mirrors_max_days = {}

[aur]
# Never updated
skip = {}
# These stay from the AUR even with prefer_repos
keep = {}
# Review every PKGBUILD with cachyos-pi-scan before building it. Dangerous ones are held back
review = {}
# Reviewed, but never held back
trust = {}

[cleanup]
orphans = {}
# Orphans that are never offered for removal
keep_orphans = {}
cache = {}
# Versions of each installed package kept in pacman's cache
cache_versions = {}
journal = {}
journal_days = {}
user_caches = {}
pip = {}
uv = {}
aur_builds = {}
thumbnails = {}
# AUR builds and thumbnails unused for this many days are removed
user_cache_days = {}
# pip and uv are cleaned only above this size
user_cache_min_mb = {}

[interface]
# "auto" follows the system; "en" or "es" choose one
language = {}
# Seconds before the update starts by itself. 0 waits for Enter
countdown = {}
animation = {}
phrases = {}
color = {}
"##,
            m.pacman,
            m.aur,
            m.flatpak,
            m.firmware,
            m.cleanup,
            m.news,
            list(&p.critical),
            p.accept_renames,
            p.prefer_repos,
            list(&p.dep_mismatch_holds),
            p.rank_mirrors,
            p.mirrors_max_days,
            list(&a.skip),
            list(&a.keep),
            a.review,
            list(&a.trust),
            c.orphans,
            list(&c.keep_orphans),
            c.cache,
            c.cache_versions,
            c.journal,
            c.journal_days,
            c.user_caches,
            c.pip,
            c.uv,
            c.aur_builds,
            c.thumbnails,
            c.user_cache_days,
            c.user_cache_min_mb,
            toml::Value::from(i.language.as_str()),
            i.countdown,
            i.animation,
            i.phrases,
            i.color,
        )
    }
}

fn unknown(key: &str) -> String {
    t!("Unknown setting, ignored: {key}", "Ajuste desconocido, no se usa: {key}")
}

// ── The Bash version's file ────────────────────────────────────────────────

const OLD_KEYS: [&str; 26] = [
    "ENABLE_PACMAN",
    "ENABLE_AUR",
    "ENABLE_FLATPAK",
    "ENABLE_FIRMWARE",
    "AUR_SKIP_PACKAGES",
    "ENABLE_AUR_SCAN",
    "AUR_SCAN_TRUST",
    "CLEANUP_ORPHANS",
    "CLEANUP_CACHE",
    "CLEANUP_JOURNAL",
    "JOURNAL_VACUUM_DAYS",
    "CLEANUP_USER_CACHES",
    "CLEANUP_USER_CACHE_PIP",
    "CLEANUP_USER_CACHE_UV",
    "CLEANUP_USER_CACHE_AUR_BUILDS",
    "CLEANUP_USER_CACHE_THUMBNAILS",
    "USER_CACHE_MAX_DAYS",
    "USER_CACHE_MIN_SIZE_MB",
    "ENABLE_PHRASES",
    "ENABLE_COLORS",
    "CRITICAL_PACKAGES",
    "DEP_MISMATCH_HOLDS",
    "PACMAN_AUTO_RESOLVE_CONFLICTS",
    "RATE_MIRRORS",
    "RATE_MIRRORS_MAX_AGE_DAYS",
    "ENABLE_NEWS",
];

/// Settings that meant something once.
const GONE: [&str; 4] = ["ENABLE_DOCKER", "AUR_HELPER", "ENABLE_LOGGING", "LOG_DIR"];

/// Sets one old key. False when the key or its value means nothing.
fn set_old(c: &mut Config, key: &str, value: &str) -> bool {
    fn put<T: std::str::FromStr>(to: &mut T, value: &str) -> bool {
        value.parse().map(|v| *to = v).is_ok()
    }
    match key {
        "ENABLE_PACMAN" => put(&mut c.modules.pacman, value),
        "ENABLE_AUR" => put(&mut c.modules.aur, value),
        "ENABLE_FLATPAK" => put(&mut c.modules.flatpak, value),
        "ENABLE_FIRMWARE" => put(&mut c.modules.firmware, value),
        "ENABLE_NEWS" => put(&mut c.modules.news, value),
        "ENABLE_AUR_SCAN" => put(&mut c.aur.review, value),
        "CLEANUP_ORPHANS" => put(&mut c.cleanup.orphans, value),
        "CLEANUP_CACHE" => put(&mut c.cleanup.cache, value),
        "CLEANUP_JOURNAL" => put(&mut c.cleanup.journal, value),
        "JOURNAL_VACUUM_DAYS" => put(&mut c.cleanup.journal_days, value),
        "CLEANUP_USER_CACHES" => put(&mut c.cleanup.user_caches, value),
        "CLEANUP_USER_CACHE_PIP" => put(&mut c.cleanup.pip, value),
        "CLEANUP_USER_CACHE_UV" => put(&mut c.cleanup.uv, value),
        "CLEANUP_USER_CACHE_AUR_BUILDS" => put(&mut c.cleanup.aur_builds, value),
        "CLEANUP_USER_CACHE_THUMBNAILS" => put(&mut c.cleanup.thumbnails, value),
        "USER_CACHE_MAX_DAYS" => put(&mut c.cleanup.user_cache_days, value),
        "USER_CACHE_MIN_SIZE_MB" => put(&mut c.cleanup.user_cache_min_mb, value),
        "ENABLE_PHRASES" => put(&mut c.interface.phrases, value),
        "ENABLE_COLORS" => put(&mut c.interface.color, value),
        "PACMAN_AUTO_RESOLVE_CONFLICTS" => put(&mut c.pacman.accept_renames, value),
        "RATE_MIRRORS" => put(&mut c.pacman.rank_mirrors, value),
        "RATE_MIRRORS_MAX_AGE_DAYS" => put(&mut c.pacman.mirrors_max_days, value),
        "AUR_SKIP_PACKAGES" => list(&mut c.aur.skip, value),
        "AUR_SCAN_TRUST" => list(&mut c.aur.trust, value),
        "CRITICAL_PACKAGES" => list(&mut c.pacman.critical, value),
        "DEP_MISMATCH_HOLDS" => list(&mut c.pacman.dep_mismatch_holds, value),
        _ => false,
    }
}

fn list(to: &mut Vec<String>, value: &str) -> bool {
    *to = words(value);
    true
}

fn import(text: &str) -> Loaded {
    let mut l = Loaded::default();
    let mut gone = Vec::new();
    for line in text.lines().map(str::trim).filter(|x| !x.is_empty() && !x.starts_with('#')) {
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches(['"', '\'']));
        if GONE.contains(&key) {
            // Asking for something that no longer exists is worth a word; having it off is not.
            if value == "true" || key == "LOG_DIR" && text.contains("ENABLE_LOGGING=true") {
                gone.push(key.to_string());
            }
        } else if !set_old(&mut l.config, key, value) {
            l.notices.push(if OLD_KEYS.contains(&key) {
                t!(
                    "{key} had a value that means nothing ({value}): using the default",
                    "{key} tenía un valor sin sentido ({value}): uso el de fábrica"
                )
            } else {
                unknown(key)
            });
        }
    }
    if !gone.is_empty() {
        let gone = gone.join(", ");
        l.notices.push(t!("No longer exists: {gone}", "Ya no existe: {gone}"));
    }
    l
}

/// The old default list predates the CachyOS kernels, so the kernel in use may be missing.
fn add_running_kernel(sys: &Sys, c: &mut Config) {
    if let Some(name) = crate::engine::reboot::running_kernel_package(sys)
        && !c.pacman.critical.contains(&name)
    {
        c.pacman.critical.insert(0, name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(dir: &std::path::Path) -> Sys {
        Sys { home: dir.into(), config: dir.join("cfg"), root: dir.into(), ..Sys::real() }
    }

    #[test]
    fn the_file_it_writes_is_the_configuration_it_has() {
        let mut c = Config::default();
        c.aur.trust = words("one \"two\"");
        c.cleanup.journal_days = 3;
        let l = Config::parse(&c.render()).unwrap();
        assert_eq!((l.config, l.notices.len()), (c, 0));
        // Every setting there is appears in the file, with a value.
        let known = toml::Table::try_from(Config::default()).unwrap();
        let written: toml::Table = Config::default().render().parse().unwrap();
        assert_eq!(written, known);
    }

    #[test]
    fn unknown_settings_are_reported_and_wrong_ones_stop_it() {
        let l = Config::parse("[aur]\nskip = [\"a\"]\nskpi = 1\n[docker]\nx = 1\n").unwrap();
        assert_eq!(l.config.aur.skip, ["a"]);
        assert_eq!(l.notices.len(), 2);
        assert!(l.notices[0].contains("aur.skpi") && l.notices[1].contains("docker"));
        assert!(Config::parse("[cleanup]\norphans = \"no\"\n").is_err());
        assert!(Config::parse("[cleanup\n").is_err());
    }

    #[test]
    fn the_old_file_is_brought_over_once() {
        let d = tempfile::tempdir().unwrap();
        let s = sys(d.path());
        std::fs::create_dir_all(&s.config).unwrap();
        // The last line has no line feed and one value has a stray quote: the Bash version lost
        // the first and stopped at the second.
        let old = "# mine\nENABLE_FLATPAK=false\nAUR_HELPER=auto\nENABLE_DOCKER=true\nAUR_SKIP_PACKAGES=\"a  b\"\nJOURNAL_VACUUM_DAYS=soon\nWHAT=1\nAUR_SCAN_TRUST=it's\nCRITICAL_PACKAGES=linux systemd\nCLEANUP_ORPHANS=false";
        std::fs::write(s.config.join("config"), old).unwrap();
        let l = Config::load(&s, |_| None).unwrap();
        assert!(!l.config.modules.flatpak && !l.config.cleanup.orphans);
        assert_eq!(
            (l.config.aur.skip.clone(), l.config.aur.trust.clone(), l.config.cleanup.journal_days),
            (words("a b"), words("it's"), 7)
        );
        assert_eq!(l.notices.len(), 4, "{:?}", l.notices);
        assert!(l.notices[3].contains("ENABLE_DOCKER"));
        assert_eq!(std::fs::read_to_string(s.config.join("config")).unwrap(), old);

        // From now on only the new file counts.
        let again = Config::load(&s, |_| None).unwrap();
        assert_eq!((again.config, again.notices.len()), (l.config, 0));
    }

    #[test]
    fn the_environment_wins_for_one_run() {
        let d = tempfile::tempdir().unwrap();
        let s = sys(d.path());
        let l = Config::load(&s, |k| (k == "ENABLE_AUR").then(|| "false".into())).unwrap();
        assert!(!l.config.modules.aur && l.config.modules.pacman);
        assert!(!Config::path(&s).exists());
    }
}
