use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use clap::error::{ContextKind, ErrorKind};
use clap::{Arg, ArgAction, Command};
use updatelite::config::Config;
use updatelite::engine::aurscan;
use updatelite::i18n::{self, word as h};
use updatelite::sys::Sys;
use updatelite::tui::app::Options;
use updatelite::{plain, t, tui};

fn cli() -> Command {
    let flag =
        |id: &'static str, short: Option<char>, help: String| Arg::new(id).long(id).short(short).action(ArgAction::SetTrue).help(help);
    Command::new("updatelite")
        .about(h("Updates and cleans Arch Linux and CachyOS: repositories, AUR, Flatpak and firmware", "Actualiza y limpia Arch Linux y CachyOS: repositorios, AUR, Flatpak y firmware"))
        .override_usage(h("updatelite [OPTIONS]", "updatelite [OPCIONES]"))
        .help_template(h("updateLITE\n{about}\n\nUsage: {usage}\n\n{options}\n\n{after-help}\n", "updateLITE\n{about}\n\nUso: {usage}\n\n{options}\n\n{after-help}\n"))
        .after_help(h(
            "Without options it checks everything, shows what it is going to do and starts after a few seconds.\nSettings: ~/.config/updatelite/config.toml\nExit code: 0 all went well, 1 something failed, 2 it could not start",
            "Sin opciones, lo comprueba todo, enseña lo que va a hacer y empieza a los pocos segundos.\nAjustes: ~/.config/updatelite/config.toml\nCódigo de salida: 0 todo bien, 1 algo ha fallado, 2 no ha podido empezar",
        ))
        .disable_help_flag(true)
        .disable_help_subcommand(true)
        .args([
            flag("dry-run", Some('n'), t!("Show what would be done, and change nothing", "Enseñar lo que se haría, sin cambiar nada")),
            flag("now", None, t!("Start without the countdown", "Empezar sin la cuenta atrás")),
            flag("plain", None, t!("Plain text, without the interface", "Texto sin más, sin la interfaz")),
            flag("no-cleanup", None, t!("Do not remove orphans or clean caches", "No quitar huérfanos ni limpiar cachés")),
            flag("no-services", None, t!("Do not look for services that failed", "No buscar servicios que hayan fallado")),
            flag("retry-failed", None, t!("Try again the AUR packages that failed before", "Volver a probar los paquetes del AUR que fallaron")),
            flag("create-config", None, t!("Write the settings file, with every setting explained", "Escribir el fichero de ajustes, con todos explicados")),
            flag("version", Some('v'), t!("Show the version", "Ver la versión")),
            Arg::new("help").long("help").short('h').action(ArgAction::Help).help(t!("Show this help", "Ver esta ayuda")),
        ])
        .subcommand(Command::new("completions").hide(true).arg(Arg::new("shell").required(true).value_parser(clap::value_parser!(clap_complete::Shell))))
}

fn main() -> ExitCode {
    let sys = Sys::real();
    let args: Vec<OsString> = std::env::args_os().collect();
    // What paru runs in place of makepkg. It is not for people, so it does not go through the rest.
    if args.get(1).is_some_and(|a| a == "__gate") {
        let code = args.get(2).map_or(1, |gate| aurscan::serve(&sys, Path::new(gate), &args[3..]));
        return ExitCode::from(code.clamp(0, 255) as u8);
    }
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    i18n::set(i18n::detect("auto", var));
    let m = match cli().try_get_matches_from(args) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::DisplayHelp => {
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            let what = e.get(ContextKind::InvalidArg).map_or_else(|| e.to_string(), ToString::to_string);
            return refuse(&t!(
                "{what} is not an option. updatelite --help lists them",
                "{what} no es una opción. Están en updatelite --help"
            ));
        }
    };
    if let Some(("completions", c)) = m.subcommand() {
        let shell = *c.get_one::<clap_complete::Shell>("shell").expect("clap asks for it");
        clap_complete::generate(shell, &mut cli(), "updatelite", &mut std::io::stdout());
        return ExitCode::SUCCESS;
    }
    if m.get_flag("version") {
        println!("updateLITE v{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if m.get_flag("create-config") {
        return match Config::create(&sys) {
            Ok(Some(p)) => {
                println!("{}", sys.short(&p));
                ExitCode::SUCCESS
            }
            Ok(None) => {
                println!("{}", t!("There is one already: {}", "Ya hay uno: {}", sys.short(&Config::path(&sys))));
                ExitCode::SUCCESS
            }
            Err(e) => refuse(&format!("{e:#}")),
        };
    }

    let loaded = match Config::load(&sys, var) {
        Ok(l) => l,
        Err(e) => return refuse(&format!("{e:#}")),
    };
    let mut cfg = loaded.config;
    i18n::set(i18n::detect(&cfg.interface.language, var));
    cfg.interface.color &= var("NO_COLOR").is_none();
    cfg.modules.cleanup &= !m.get_flag("no-cleanup");
    if rustix::process::geteuid().is_root() {
        return refuse(&t!(
            "Run it as your user: it asks sudo for what it needs, and the AUR must never be built as root",
            "Ejecútalo con tu usuario: pide a sudo lo que necesita, y el AUR nunca se debe compilar como root"
        ));
    }
    if !sys.has("pacman") {
        return refuse(&t!(
            "There is no pacman here: updateLITE is for Arch Linux and its relatives",
            "Aquí no hay pacman: updateLITE es para Arch Linux y sus derivadas"
        ));
    }

    let opts = Options {
        dry: m.get_flag("dry-run"),
        now: m.get_flag("now"),
        retry: m.get_flag("retry-failed"),
        no_services: m.get_flag("no-services"),
    };
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && var("TERM").is_none_or(|t| t != "dumb");
    if m.get_flag("plain") || !terminal {
        return ExitCode::from(if opts.dry {
            plain::dry_run(&sys, &cfg, opts.retry, &loaded.notices)
        } else {
            plain::update(&sys, &cfg, opts.retry, !opts.no_services, &loaded.notices)
        });
    }
    match tui::run(sys.clone(), cfg.clone(), opts, loaded.notices) {
        Ok(end) => {
            plain::farewell(&sys, &cfg, &end);
            ExitCode::from(end.code)
        }
        Err(e) => refuse(&format!("{e:#}")),
    }
}

/// It could not even start.
fn refuse(why: &str) -> ExitCode {
    eprintln!("updatelite: {why}");
    ExitCode::from(2)
}
