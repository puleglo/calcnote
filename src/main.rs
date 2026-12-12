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
mod word_preview;

use std::path::PathBuf;

fn main() -> eframe::Result {
    updater::cleanup_old_binary();
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut vault_arg: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                shot = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--vault" if i + 1 < args.len() => {
                vault_arg = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--help" | "-h" => {
                println!("calcnote [--vault <folder>] [--screenshot <file.png>]");
                return Ok(());
            }
            _ => {}
        }
        i += 1;
    }

    // Screenshots use a fresh copy of the sample worksheets so the picture is always the same.
    let vault = if shot.is_some() {
        let v = std::env::temp_dir().join("calcnote-screenshot-vault");
        for (name, s) in vault::samples() {
            let _ = vault::save(&v.join(format!("{name}.{}", vault::EXT)), &s);
        }
        v
    } else {
        let v = vault::initial_vault(vault_arg);
        if !v.exists() || vault::same_vault_path(&v, &vault::default_vault()) {
            vault::seed(&v);
        }
        let _ = vault::register_vault(&v);
        v
    };

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Calcnote")
            .with_app_id("calcnote")
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("Calcnote", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, vault, shot)))))
}
