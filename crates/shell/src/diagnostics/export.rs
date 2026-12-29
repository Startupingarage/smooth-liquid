// Smooth Liquid. Added by Startupingarage on 2026-12-29.
use super::{barrier, report, sender, Export, Period};
use crate::app::App;
use crate::jobs::Msg;
use crate::state::{Page, What};
use crate::views::topic;
use smooth_core::i18n::tr;
use smooth_platform::util;
use std::io;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Period(Period),
    RustyFiles,
    Save,
    Reveal,
}

fn save(period: Period, include_rf: bool) -> Export {
    let name = report::filename(period, util::local_now());
    let path = match crate::pick::save_logs(&name) {
        Ok(Some(path)) => path,
        Ok(None) => return Export::Idle,
        Err(_) => return Export::Failed,
    };
    if sender().is_some_and(|tx| !barrier(tx, Duration::from_secs(3))) {
        return Export::Failed;
    }
    match report::save(&util::data_dir(), &path, period, include_rf) {
        Ok(size) => Export::Saved(path, size),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Export::Exists,
        Err(_) => Export::Failed,
    }
}

impl App {
    pub fn diagnostics_action(&mut self, action: Action) {
        let options = &mut self.st.diagnostics;
        if matches!(options.export, Export::Busy) {
            return;
        }
        match action {
            Action::Period(period) => options.period = period,
            Action::RustyFiles => options.rustyfiles ^= true,
            Action::Reveal => {
                let Export::Saved(path, _) = &options.export else {
                    return;
                };
                let path = path.clone();
                self.expect();
                self.close(false);
                util::thread("show-diagnostics", move || util::reveal(&path.to_string_lossy()));
            }
            Action::Save => {
                let (period, include_rf) = (options.period, options.rustyfiles);
                options.export = Export::Busy;
                let link = self.link.clone();
                self.close(false);
                // The Windows picker owns a separate STA. Compression never
                // occupies the panel thread or holds the journal open.
                if std::thread::Builder::new()
                    .name("liquid-export".into())
                    .spawn(move || {
                        link.send(Msg::LogExport(save(period, include_rf)));
                    })
                    .is_err()
                {
                    self.diagnostics_done(Export::Failed);
                }
            }
        }
        self.dirty |= topic::VIEW;
    }

    pub fn diagnostics_done(&mut self, result: Export) {
        let status = match &result {
            Export::Saved(_, _) => Some(tr("Logs saved")),
            Export::Failed => Some(tr("Could not save logs. Check the folder and free space.")),
            Export::Exists => Some(tr("This file already exists. Choose a different name.")),
            _ => None,
        };
        self.st.diagnostics.export = result;
        self.dirty |= topic::VIEW;
        if let Some(text) = status {
            self.say(tr("Diagnostics"), text);
        }
        if self.panel().is_none() && !self.game {
            self.open(What::Settings(Page::Diagnostics), None, None);
        }
    }
}
