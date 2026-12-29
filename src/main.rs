// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

mod app;
mod cleaner;
mod env;
mod i18n;
mod registry;
mod scan;
mod ui;
mod util;
mod versions;

use std::io;
use std::process::ExitCode;

use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;

use crate::i18n::Lang;

const USAGE: &str = "spotless - TUI cache cleaner for developer, AI and gaming environments

USAGE:
    spotless [OPTIONS]

OPTIONS:
    --lang <en|zh>   Interface language (default: en; toggle in-app with L)
    -h, --help       Print help
    -V, --version    Print version";

fn main() -> ExitCode {
    let lang = match parse_args(std::env::args().skip(1)) {
        Ok(Some(lang)) => lang,
        Ok(None) => return ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        ratatui::restore();
        original_hook(info);
    }));
    let result = ratatui::try_init().and_then(|mut terminal| {
        let result = run(&mut terminal, lang);
        ratatui::restore();
        result
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// `Ok(None)`：已打印帮助 / 版本后应直接退出 / help or version printed, exit normally
fn parse_args(argv: impl IntoIterator<Item = String>) -> Result<Option<Lang>, String> {
    let mut args = argv.into_iter();
    let mut lang = Lang::En;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--lang" => {
                let value = args.next().ok_or("--lang requires a value (en or zh)")?;
                lang = Lang::parse(&value)
                    .ok_or_else(|| format!("unknown language {value:?} (expected en or zh)"))?;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            other => return Err(format!("unexpected argument {other:?}")),
        }
    }
    Ok(Some(lang))
}

fn run(terminal: &mut DefaultTerminal, lang: Lang) -> io::Result<()> {
    let mut app = app::App::new(registry::registry(), env::Env::from_env(), lang);
    loop {
        terminal.draw(|f| ui::draw(f, &app))?;
        if event::poll(app::TICK)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && app.handle_key(key)
        {
            break;
        }
        app.drain_msgs();
        app.tick();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(list: &[&str]) -> impl IntoIterator<Item = String> {
        list.iter().map(|s| s.to_string())
    }

    #[test]
    fn default_language_is_english() {
        assert_eq!(parse_args(argv(&[])), Ok(Some(Lang::En)));
        assert_eq!(parse_args(argv(&["--lang", "zh"])), Ok(Some(Lang::Zh)));
        assert_eq!(parse_args(argv(&["--lang", "zh-CN"])), Ok(Some(Lang::Zh)));
        assert_eq!(parse_args(argv(&["--lang", "en"])), Ok(Some(Lang::En)));
    }

    #[test]
    fn help_and_version_exit_without_running() {
        assert_eq!(parse_args(argv(&["-h"])), Ok(None));
        assert_eq!(parse_args(argv(&["--version"])), Ok(None));
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse_args(argv(&["--lang"])).is_err());
        assert!(parse_args(argv(&["--lang", "fr"])).is_err());
        assert!(parse_args(argv(&["--unknown"])).is_err());
    }
}
