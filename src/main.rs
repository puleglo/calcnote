//! Calcnote: a live math worksheet with units, graphs and matrices, in an Obsidian-style window.
#![cfg_attr(all(not(test), target_os = "windows"), windows_subsystem = "windows")]

use calcnote::{math, mcdx, model, smath, vault, xmcd};

mod app;
mod chrome;
mod editor;
mod func_catalog;
mod plot;
mod render;
mod sheet_view;
mod theme;
mod updater;
mod win_assoc;
mod word_preview;

use std::path::PathBuf;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icons/calcnote_app.png");

fn load_window_icon() -> Option<eframe::egui::IconData> {
    let rgba = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(eframe::egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CliArgs {
    shot: Option<PathBuf>,
    vault_arg: Option<PathBuf>,
    open_files: Vec<PathBuf>,
    help: bool,
}

fn parse_cli_args<I, S>(args: I) -> CliArgs
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut parsed = CliArgs::default();
    let mut i = 1;
    let mut positional_only = false;
    while i < args.len() {
        let arg = args[i].as_str();
        if positional_only {
            parsed.open_files.push(PathBuf::from(arg));
            i += 1;
            continue;
        }
        match arg {
            "--" => positional_only = true,
            "--screenshot" if i + 1 < args.len() => {
                parsed.shot = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--vault" if i + 1 < args.len() => {
                parsed.vault_arg = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--help" | "-h" => {
                parsed.help = true;
                return parsed;
            }
            _ if !arg.starts_with('-') => {
                parsed.open_files.push(PathBuf::from(arg));
            }
            _ => {}
        }
        i += 1;
    }
    parsed
}

fn main() -> eframe::Result {
    updater::cleanup_old_binary();
    let cli = parse_cli_args(std::env::args());
    if cli.help {
        println!("calcnote [--vault <folder>] [--screenshot <file.png>] [file.calc ...]");
        return Ok(());
    }
    let shot = cli.shot;
    let vault_arg = cli.vault_arg;
    let open_files = cli.open_files;

    // Screenshots use a fresh copy of the sample worksheets so the picture is always the same.
    let vault = if shot.is_some() {
        let v = std::env::temp_dir().join("calcnote-screenshot-vault");
        for (name, s) in vault::samples() {
            let _ = vault::save(&v.join(format!("{name}.{}", vault::EXT)), &s);
        }
        v
    } else {
        let _ = win_assoc::ensure_registered();
        let v = vault::initial_vault(vault_arg);
        if !v.exists() || vault::same_vault_path(&v, &vault::default_vault()) {
            vault::seed(&v);
        }
        let _ = vault::register_vault(&v);
        v
    };

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Calcnote")
        .with_app_id("calcnote")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([760.0, 480.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Calcnote",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, vault, shot, open_files)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_window_icon_decodes() {
        let icon = load_window_icon().expect("embedded app icon decodes");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }

    #[test]
    fn cli_parses_flags_and_positional_files() {
        let parsed = parse_cli_args([
            "calcnote.exe",
            "--vault",
            r"C:\My Vault",
            r"C:\Temp\demo sheet.calc",
            "--screenshot",
            "out.png",
            "--",
            "-weird-name.calc",
        ]);
        assert!(!parsed.help);
        assert_eq!(parsed.vault_arg, Some(PathBuf::from(r"C:\My Vault")));
        assert_eq!(parsed.shot, Some(PathBuf::from("out.png")));
        assert_eq!(
            parsed.open_files,
            vec![
                PathBuf::from(r"C:\Temp\demo sheet.calc"),
                PathBuf::from("-weird-name.calc"),
            ]
        );
    }
}
