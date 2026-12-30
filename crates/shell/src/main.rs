// Smooth Liquid. Modified by Startupingarage on 2026-12-30. See CHANGES.md.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod browser;
mod clips;
mod diagnostics;
mod drop;
mod files;
mod folder_default;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod mem_review;
mod overlay;
mod palette;
mod pick;
mod processes;
mod render;
mod search;
mod setup;
mod snap;
mod state;
mod studio;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use smooth_platform::{taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "smooth [option]
  (nothing)     open setup, or run the installed copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --install     install in your profile and run
  --install-only install without starting
  --portable    run the full shell from the current file
  --uninstall   remove that copy
  --version";

const HELP_RU: &str = "smooth [параметр]
  без параметров   выбор установки или запуск установленной версии
  --try            запуск рядом с панелью Windows без перехвата клавиш
  --quit           выход из Smooth
  --restore        вернуть панель задач Windows
  --install        установка и запуск
  --install-only   установка без запуска
  --portable       запуск полной версии без установки
  --uninstall      удаление Smooth Liquid
  --version        версия";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

// An Electron-based terminal or IDE can start the installer in Node mode.
// Inheriting it makes desktop apps exit successfully without showing a window.
// Clear only our copy, before creating the watchdog or any launch threads.
fn prepare_launch_environment() {
    std::env::remove_var("ELECTRON_RUN_AS_NODE");
}

fn main() {
    prepare_launch_environment();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_language(util::system_look().polish, util::russian_ui());
    match first {
        "" if !install::installed() => end(setup::choose()),
        "" if std::env::current_exe().is_ok_and(|exe| guard::launch_independent(&exe)) => (),
        "" | "--portable" | "--try" => run(first == "--try", false),
        "--login" => {
            if install::login_enabled() {
                // A logon trigger may beat Explorer. Leave the normal Run entry
                // as a fallback if the interactive shell is not up yet.
                for _ in 0..80 {
                    if !taskbar::explorer_bars().is_empty() {
                        run(false, true);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--verify-modules" if std::env::var_os("SMOOTH_TEST_HIVE").is_some() => {
            if files::verify_modules().is_err() {
                std::process::exit(1);
            }
        }
        "--folder" if args.len() == 2 => folder_default::request(arg(1)),
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        taskbar::PLACE => taskbar::place(&args[1..]),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => {
            let _ = win::call(win::Call::Restore);
            taskbar::restore();
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" | "--install-only" => end(install::install(first == "--install")),
        "--uninstall" => end(install::uninstall()),
        "--liquid-claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{}", if smooth_core::i18n::russian() { HELP_RU } else { HELP }),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool, login: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // The second logon source must never open Settings or steal focus.
        if login {
            return;
        }
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    if setup::other_shell() && !win::there() && std::env::var_os("SMOOTH_TEST").is_none() {
        if !login {
            setup::conflict();
        }
        return;
    }
    if login && !install::login_enabled() {
        return;
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOTH_TEST").is_some(), screens };
    if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        diagnostics::Event::Panic.record();
        diagnostics::request_flush();
        let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {
            diagnostics::Event::Exit.record();
            diagnostics::finish();
        }
        Ok(Err(e)) => {
            diagnostics::Event::Error.with(e.code().0 as u32);
            taskbar::give_back(PATIENCE);
            diagnostics::finish();
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            diagnostics::finish();
            std::process::exit(guard::PANIC as i32);
        }
    }
}

#[test]
fn desktop_launch_does_not_inherit_node_mode() {
    // Use a separate process to avoid touching other tests' environment.
    const CHILD: &str = "SMOOTH_TEST_LAUNCH_CHILD";
    const NODE: &str = "ELECTRON_RUN_AS_NODE";
    if std::env::var_os(CHILD).is_some() {
        assert_eq!(std::env::var(NODE).as_deref(), Ok("1"));
        prepare_launch_environment();
        assert!(std::env::var_os(NODE).is_none());
        assert!(std::env::var_os(CHILD).is_some());
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "desktop_launch_does_not_inherit_node_mode"]).env(CHILD, "1").env(NODE, "1").status().unwrap();
    assert!(status.success());
}
