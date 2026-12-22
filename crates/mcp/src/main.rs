mod agent;
mod analyze;
mod bds;
mod bridge;
mod camera;
mod clock;
mod content_log;
mod docs;
mod drivers;
mod embedded;
mod error;
mod events;
mod frame_file;
mod game_files;
mod gametest;
mod inject;
mod input;
mod install;
mod keys;
mod log_diagnostics;
mod nbt;
mod oreui;
mod pack_sync;
mod packs;
mod platform;
mod prompts;
mod recorder;
mod rpc;
mod screen_text;
mod session;
mod still;
#[cfg(test)]
mod testdir;
mod timeline;
mod tools;
mod ui_tree;
mod unstable;
mod world;
mod worlds;
mod ws;

use std::{io, sync::Arc};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("bridge-files") => {
            // Emit files without installing anything in a game profile.
            let Some(pack) = embedded::PACKS
                .iter()
                .find(|pack| pack.folder.contains("Bridge"))
            else {
                eprintln!("Build the Bridge before compiling bedrock-mcp.");
                std::process::exit(1);
            };
            if let Err(error) = serde_json::to_writer(io::stdout().lock(), pack.files) {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
        Some("docs") => {
            print!("{}", tools::reference());
            return;
        }
        Some("check") => std::process::exit(docs::check::cli(std::env::args_os().nth(2))),
        Some("prepare-websocket") => {
            let install = install::Install::from_env();
            if let Err(error) =
                game_files::prepare_websocket(&install.prefix, install.game_pid().is_some())
            {
                eprintln!("bedrock-mcp: {error}");
                std::process::exit(1);
            }
            return;
        }
        Some("--version") => {
            println!("bedrock-mcp {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {}
    }
    let toolsets = tools::Toolsets::from_env().unwrap_or_else(|error| {
        eprintln!("bedrock-mcp: {error}");
        std::process::exit(2);
    });
    let mut session = session::Session::new(
        install::Install::from_env(),
        Arc::new(clock::SystemClock),
        toolsets,
    );
    let input = io::BufReader::new(io::stdin());
    if let Err(error) = rpc::serve(input, io::stdout().lock(), &mut session) {
        eprintln!("bedrock-mcp: {error}");
        std::process::exit(1);
    }
}
