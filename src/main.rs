//! MxBattery : la batterie des souris et claviers Logitech dans la zone de notification Windows.
//! Portage en Rust de MxAkku, de Jan Heinemann (https://github.com/JanHeinemannSH/MxAkku).
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
#[cfg(feature = "demo")]
mod demo;
mod gfx;
mod hid;
mod hidpp;
mod history;
mod lang;
mod menu;
mod monitor;
mod settings;
#[cfg(any(test, feature = "demo"))]
mod sim;
mod win;

use hid::{Event, HidBus};
use monitor::{Control, Monitor};
use std::fmt::Write as _;
use std::ptr::null;
use std::sync::Arc;
use std::time::Instant;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::System::Threading::CreateMutexW;

fn main() {
    let option = std::env::args().nth(1).unwrap_or_default();
    match option.as_str() {
        "--preview" => {
            gfx::start();
            gfx::preview_sheet().save_png(&beside_exe("preview.png"));
        }
        "--test" | "--debug" => test(option == "--debug"),
        _ => start(),
    }
}

fn start() {
    // Un seul exemplaire à la fois ; Windows libère le verrou à la fin du programme
    unsafe {
        CreateMutexW(null(), 1, win::wide("MxBattery_SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }
    let wake = Arc::new(Event::new(false));
    #[cfg(feature = "demo")]
    app::run(true, wake, demo::Demo::new);
    #[cfg(not(feature = "demo"))]
    {
        let for_bus = wake.clone();
        app::run(false, wake, move || HidBus::new(for_bus));
    }
}

/// Une seule recherche, résultat dans test.txt à côté de l'exe et dans la console si elle existe.
/// Avec `--debug`, debug.txt contient en plus les échanges bruts (et des identifiants d'appareils).
fn test(debug: bool) {
    let started = Instant::now();
    let bus = HidBus::new(Arc::new(Event::new(false)));
    let mut m = Monitor::new(bus, Arc::new(Control::default()), Box::new(|_| {}));
    m.log = debug.then(String::new);
    m.scan();
    let l = lang::Lang::load(None);
    let mut out = format!("MxBattery {}\r\n", env!("CARGO_PKG_VERSION"));
    if m.devices().is_empty() {
        let _ = write!(out, "{}\r\n", l.no_device());
    }
    for d in m.devices() {
        let level = l.percent(d.reading.percent, d.reading.estimated);
        let state = match (d.reading.charging, d.reading.full) {
            (true, _) => format!(" ({})", l.charging()),
            (_, true) => format!(" ({})", l.full()),
            _ => String::new(),
        };
        let name = d.name.as_deref().unwrap_or(l.unnamed());
        let _ = write!(out, "{}{state}\r\n", l.labelled(name, &level));
    }
    let _ = write!(out, "{} ms\r\n", started.elapsed().as_millis());
    let _ = std::fs::write(beside_exe("test.txt"), &out);
    if let Some(log) = &m.log {
        let _ = std::fs::write(beside_exe("debug.txt"), log);
    }
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    use std::io::Write;
    let _ = write!(std::io::stdout(), "\r\n{out}");
}

fn beside_exe(name: &str) -> std::path::PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(name)
}
