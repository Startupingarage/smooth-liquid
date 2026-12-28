// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Native first-launch choices for the single-file distribution.
use crate::install;
use smooth_core::i18n::{polish, russian};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, MessageBoxW, MB_ICONINFORMATION, MB_OK};

const INSTALL: i32 = 101;
const TRY: i32 = 102;

fn local(ru: &'static str, pl: &'static str, en: &'static str) -> &'static str {
    if russian() {
        ru
    } else if polish() {
        pl
    } else {
        en
    }
}

fn strings() -> [HSTRING; 4] {
    [
        local("Панель и RustyFiles для Windows 10 / 11 x64", "Pasek dla Windows 10 / 11 x64", "A taskbar for Windows 10 / 11 x64"),
        if smooth_platform::util::win11() {
            local(
                "Включены RustyFiles, rexplorer, поиск fd и анализ места dust. Стекло обрабатывается на этом компьютере. Windows может запросить разрешение на захват без рамки.",
                "Szkło pokazuje okna pod paskiem. Obraz jest przetwarzany na tym komputerze. Windows może zapytać o zgodę na przechwytywanie bez ramki.",
                "Glass shows the windows behind the bar. Images are processed on this PC. Windows may ask for permission to capture without a border.",
            )
        } else {
            local(
                "Режим совместимости с Windows 10 22H2. Стекло панели показывает рабочий стол без захвата окон. В RustyFiles доступен матовый или сплошной фон.",
                "Tryb zgodności z Windows 10 22H2. Pasek pokazuje pulpit bez przechwytywania okien. RustyFiles używa matowego lub jednolitego tła.",
                "Windows 10 22H2 compatibility mode. The bar uses desktop glass without window capture. RustyFiles uses a matte or solid background.",
            )
        },
        local(
            "Установить и запустить\nТолько для вас, без прав администратора. Панель Windows скроется до выхода из Smooth Liquid.",
            "Zainstaluj i uruchom\nTylko dla Ciebie, bez uprawnień administratora. Pasek Windows wróci po zamknięciu Smooth Liquid.",
            "Install and start\nJust for you, no administrator rights required. The Windows taskbar returns when you quit Smooth Liquid.",
        ),
        local(
            "Попробовать без установки\nПанель Windows и сочетания клавиш останутся на месте.",
            "Wypróbuj bez instalacji\nZachowaj pasek Windows i skróty klawiaturowe.",
            "Try without installing\nKeep your Windows taskbar and keyboard shortcuts.",
        ),
    ]
    .map(HSTRING::from)
}

pub fn choose() -> Result<()> {
    let title = HSTRING::from(format!("{}  {}", smooth_core::APP, env!("CARGO_PKG_VERSION")));
    let [heading, text, install_label, trial_label] = strings();
    let buttons = [TASKDIALOG_BUTTON { nButtonID: INSTALL, pszButtonText: PCWSTR(install_label.as_ptr()) }, TASKDIALOG_BUTTON { nButtonID: TRY, pszButtonText: PCWSTR(trial_label.as_ptr()) }];
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        pszMainInstruction: PCWSTR(heading.as_ptr()),
        pszContent: PCWSTR(text.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: INSTALL,
        ..Default::default()
    };
    let mut button = 0;
    unsafe {
        TaskDialogIndirect(&config, Some(&mut button), None, None)?;
    }
    match button {
        INSTALL => install::install(true)?,
        TRY => crate::run(true, false),
        _ => {}
    }
    Ok(())
}

// The old Smooth host is an invisible top-level window. Do not send it
// messages, change its profile, or contend for the same shell shortcuts.
pub fn other_shell() -> bool {
    unsafe { FindWindowW(w!("SmoothShellHost"), None).is_ok() }
}

pub fn conflict() {
    let text = HSTRING::from(local(
        "Сейчас работает другая версия Smooth. Закройте ее через меню панели и запустите Smooth Liquid снова.",
        "Działa już inna wersja Smooth. Zamknij ją w menu paska i uruchom Smooth Liquid ponownie.",
        "A different version of Smooth is running. Quit it from the bar menu and start Smooth Liquid again.",
    ));
    unsafe {
        MessageBoxW(None, &text, w!("Smooth Liquid"), MB_OK | MB_ICONINFORMATION);
    }
}
