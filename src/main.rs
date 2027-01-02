mod access;
mod app;
mod backup;
mod cli;
mod curves;
mod device;
mod mirror;
mod mix;
mod presets;
mod program;
#[cfg(test)]
mod samples;
mod session;
mod settings;
mod sound;
mod sounds;
mod state;
mod storage;
mod updates;

use std::process::ExitCode;

use cli::Command;

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == device::HOLD)
    {
        return match device::hold() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    if let Some(what) = std::env::args_os().nth(1) {
        let socket = || std::env::args_os().nth(2).map(Into::into);
        if what == mix::MIX {
            return match mix::guard::run(socket()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(()) => ExitCode::FAILURE,
            };
        } else if what == mix::WORK {
            return mix::service::run(socket());
        } else if what == mix::service::PUT_BACK {
            return mix::service::put_back(socket());
        }
    }
    // `ctl` talks to a running headless app and never starts one.
    #[cfg(feature = "remote")]
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "ctl") {
        gpui_remote::Remote::new().run(gpui::Application::with_platform, |_| {});
        return ExitCode::SUCCESS;
    }
    #[cfg(feature = "remote")]
    let args = gpui_remote::app_args();
    #[cfg(not(feature = "remote"))]
    let args = std::env::args_os().collect::<Vec<_>>();

    match cli::parse(args.into_iter().skip(1)) {
        Ok(Command::App(options)) => {
            app::run(options);
            ExitCode::SUCCESS
        }
        Ok(Command::Dump { source, raw }) => match cli::dump(&source, raw.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        },
        Ok(Command::Help) => {
            println!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}\n\n{}", cli::USAGE);
            ExitCode::from(2)
        }
    }
}
