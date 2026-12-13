//! The vault: a plain folder of worksheet files, plus the sample worksheets for a new vault.

use crate::model::{Kind, PlotSpec, Sheet};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

pub const EXT: &str = "calc";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultRegistry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<PathBuf>,
    #[serde(default)]
    pub recent: Vec<PathBuf>,
}

pub fn config_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("Calcnote").join("vaults.json");
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join("Library/Application Support/Calcnote/vaults.json");
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("calcnote").join("vaults.json");
        }
    }
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config").join("calcnote").join("vaults.json")
}

pub fn vault_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn same_vault_path(a: &Path, b: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
        norm(a) == norm(b)
    }
    #[cfg(not(target_os = "windows"))]
    {
        a == b
    }
}

pub fn load_registry_at(path: &Path) -> VaultRegistry {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_registry_at(path: &Path, reg: &VaultRegistry) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(reg).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

pub fn load_registry() -> VaultRegistry {
    load_registry_at(&config_path())
}

pub fn register_vault_in(reg: &mut VaultRegistry, vault: &Path) {
    if vault.as_os_str().is_empty() {
        return;
    }
    let pb = vault.to_path_buf();
    reg.recent.retain(|p| !same_vault_path(p, &pb));
    reg.recent.insert(0, pb.clone());
    reg.recent.truncate(20);
    reg.active = Some(pb);
}

pub fn register_vault_at(cfg: &Path, vault: &Path) -> VaultRegistry {
    let mut reg = load_registry_at(cfg);
    register_vault_in(&mut reg, vault);
    let _ = save_registry_at(cfg, &reg);
    reg
}

pub fn register_vault(vault: &Path) -> VaultRegistry {
    register_vault_at(&config_path(), vault)
}

pub fn remove_from_registry_in(reg: &mut VaultRegistry, vault: &Path) {
    reg.recent.retain(|p| !same_vault_path(p, vault));
    if reg.active.as_ref().is_some_and(|a| same_vault_path(a, vault)) {
        reg.active = reg.recent.first().cloned();
    }
}

pub fn remove_from_registry_at(cfg: &Path, vault: &Path) -> VaultRegistry {
    let mut reg = load_registry_at(cfg);
    remove_from_registry_in(&mut reg, vault);
    let _ = save_registry_at(cfg, &reg);
    reg
}

pub fn remove_from_registry(vault: &Path) -> VaultRegistry {
    remove_from_registry_at(&config_path(), vault)
}

/// Choose the initial vault on startup: CLI `--vault`, then `CALCNOTE_VAULT`, then last active vault, else default.
pub fn initial_vault(cli_arg: Option<PathBuf>) -> PathBuf {
    if let Some(v) = cli_arg {
        return v;
    }
    if let Ok(v) = std::env::var("CALCNOTE_VAULT") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    let reg = load_registry();
    if let Some(active) = reg.active {
        if active.is_dir() {
            return active;
        }
    }
    default_vault()
}

pub fn default_vault() -> PathBuf {
    if let Ok(v) = std::env::var("CALCNOTE_VAULT") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Calcnote Vault")
}

pub fn unique_copy_path(vault: &Path, src_rel: &Path, dest_dir_rel: &Path) -> PathBuf {
    let stem = title_of(src_rel);
    let direct = dest_dir_rel.join(format!("{stem}.{EXT}"));
    if src_rel.parent() != Some(dest_dir_rel) && !vault.join(&direct).exists() {
        return direct;
    }
    (1..).map(|n| {
        let suffix = if n == 1 { "copy".into() } else { format!("copy {n}") };
        dest_dir_rel.join(format!("{stem} ({suffix}).{EXT}"))
    }).find(|p| !vault.join(p).exists()).unwrap()
}

#[cfg(test)]
#[test]
fn unique_copy_path_avoids_existing_names() {
    let vault = std::env::temp_dir().join(format!("calcnote-copy-path-{}", std::process::id()));
    std::fs::create_dir_all(vault.join("folder")).unwrap();
    let src = Path::new("example.calc");
    std::fs::write(vault.join(src), b"").unwrap();
    assert_eq!(unique_copy_path(&vault, src, Path::new("folder")), Path::new("folder/example.calc"));
    let copy = unique_copy_path(&vault, src, Path::new(""));
    assert_eq!(copy, Path::new("example (copy).calc"));
    std::fs::write(vault.join(&copy), b"").unwrap();
    assert_eq!(unique_copy_path(&vault, src, Path::new("")), Path::new("example (copy 2).calc"));
    std::fs::remove_file(vault.join(src)).unwrap();
    std::fs::remove_file(vault.join(copy)).unwrap();
    std::fs::remove_dir(vault.join("folder")).unwrap();
    std::fs::remove_dir(vault).unwrap();
}

#[cfg(test)]
#[test]
fn vault_registry_roundtrip_dedup_and_remove() {
    let dir = std::env::temp_dir().join(format!("calcnote-reg-test-{}", std::process::id()));
    let cfg = dir.join("vaults.json");
    let v1 = dir.join("Vault One");
    let v2 = dir.join("Vault Two");

    let r1 = register_vault_at(&cfg, &v1);
    assert_eq!(r1.active.as_deref(), Some(v1.as_path()));
    assert_eq!(r1.recent, vec![v1.clone()]);

    let r2 = register_vault_at(&cfg, &v2);
    assert_eq!(r2.active.as_deref(), Some(v2.as_path()));
    assert_eq!(r2.recent, vec![v2.clone(), v1.clone()]);

    // Re-registering v1 moves it back to the top without duplicating.
    let r3 = register_vault_at(&cfg, &v1);
    assert_eq!(r3.active.as_deref(), Some(v1.as_path()));
    assert_eq!(r3.recent, vec![v1.clone(), v2.clone()]);

    let r4 = remove_from_registry_at(&cfg, &v2);
    assert_eq!(r4.recent, vec![v1.clone()]);
    assert_eq!(load_registry_at(&cfg), r4);

    let _ = std::fs::remove_file(&cfg);
    let _ = std::fs::remove_dir(&dir);
}

/// Every worksheet in the vault, as paths relative to it, folders first.
pub fn list(vault: &Path) -> Vec<PathBuf> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort_by_key(|p| (!p.is_dir(), p.file_name().map(|s| s.to_string_lossy().to_lowercase())));
        for p in entries {
            let hidden = p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true);
            if hidden {
                continue;
            }
            if p.is_dir() && depth < 6 {
                walk(base, &p, out, depth + 1);
            } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                e.eq_ignore_ascii_case(EXT)
                    || e.eq_ignore_ascii_case("xmcd")
                    || e.eq_ignore_ascii_case("mcdx")
                    || e.eq_ignore_ascii_case("sm")
            }) {
                if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
    let mut out = vec![];
    walk(vault, vault, &mut out, 0);
    out
}

pub fn load(path: &Path) -> Result<Sheet, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("mcdx") {
        return crate::mcdx::import_mcdx_file(path);
    }
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if ext.eq_ignore_ascii_case("xmcd") {
        return crate::xmcd::import_xmcd_with_base(&s, path.parent().unwrap_or_else(|| Path::new(".")));
    }
    if ext.eq_ignore_ascii_case("sm") {
        return crate::smath::import_sm(&s);
    }
    serde_json::from_str(&s).map_err(|e| format!("not a worksheet: {e}"))
}

pub fn save(path: &Path, sheet: &Sheet) -> Result<(), String> {
    save_with_path(path, sheet).map(|_| ())
}

/// Save the worksheet and return the actual path written, which can differ for imports.
pub fn save_with_path(path: &Path, sheet: &Sheet) -> Result<PathBuf, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("sm") || ext.eq_ignore_ascii_case("mcdx") {
        let folder = path.parent().unwrap_or_else(|| Path::new(""));
        let stem = path.file_stem().expect("a worksheet with an extension has a file stem");
        return save_new_native(folder, stem, sheet);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let s = if ext.eq_ignore_ascii_case("xmcd") {
        crate::xmcd::export_xmcd(sheet)
    } else {
        serde_json::to_string_pretty(sheet).map_err(|e| e.to_string())?
    };
    std::fs::write(path, s).map_err(|e| e.to_string())?;
    Ok(path.to_path_buf())
}

/// Create a new native worksheet without overwriting any existing path.
pub fn save_new_native(folder: &Path, stem: &OsStr, sheet: &Sheet) -> Result<PathBuf, String> {
    let s = serde_json::to_string_pretty(sheet).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    worksheet_paths(folder, stem)
        .find_map(|target| match std::fs::File::create_new(&target) {
            Ok(mut file) => {
                let result = file.write_all(s.as_bytes());
                drop(file);
                if result.is_err() {
                    let _ = std::fs::remove_file(&target);
                }
                Some(result.map(|()| target).map_err(|e| e.to_string()))
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists || target.symlink_metadata().is_ok() => None,
            Err(e) => Some(Err(e.to_string())),
        })
        .expect("worksheet names are available until a file can be created or another error occurs")
}

pub fn write_export(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::math::replace_file(path, data).map_err(|err| format!("{}: {err}", path.display()))
}

pub fn title_of(rel: &Path) -> String {
    rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// A path for a new file that doesn't exist yet.
pub fn unique_path(vault: &Path, folder: &Path, stem: &str) -> PathBuf {
    worksheet_paths(folder, OsStr::new(stem)).find(|rel| !vault.join(rel).exists()).unwrap()
}

fn worksheet_paths(folder: &Path, stem: &OsStr) -> impl Iterator<Item = PathBuf> {
    (0..).map(move |k| {
        let mut name = stem.to_os_string();
        if k == 0 {
            name.push(format!(".{EXT}"));
        } else {
            name.push(format!(" {k}.{EXT}"));
        }
        folder.join(name)
    })
}

fn sheet(items: &[(Kind, f32, f32, &str)]) -> Sheet {
    let mut s = Sheet::default();
    for (k, x, y, t) in items {
        s.add(*k, *x, *y, t);
    }
    s
}

pub fn samples() -> Vec<(&'static str, Sheet)> {
    use Kind::*;
    let mut start = sheet(&[
        (Text, 40.0, 24.0, "# Getting started\nClick anywhere on the page and type to add math. Use := to define a value and = to see a result.\nEverything below a definition updates instantly when you change it."),
        (Text, 40.0, 128.0, "## Units"),
        (Math, 40.0, 168.0, "M := 1200 kg"),
        (Math, 260.0, 168.0, "v := 27 m/s"),
        (Math, 40.0, 214.0, "E_k := 1/2 M v^2"),
        (Math, 40.0, 268.0, "E_k ="),
        (Math, 260.0, 268.0, "E_k = kJ"),
        (Math, 470.0, 268.0, "v = km/hr"),
        (Text, 40.0, 322.0, "## Functions, sums and integrals"),
        (Math, 40.0, 362.0, "f(x) := x^2 sin(x)"),
        (Math, 300.0, 362.0, "f(2) ="),
        (Math, 40.0, 420.0, "int(f(x), x, 0, π) ="),
        (Math, 330.0, 420.0, "sum(1/k^2, k, 1, 100) ="),
        (Math, 600.0, 420.0, "sqrt(2) ="),
        (Text, 40.0, 494.0, "## Matrices"),
        (Math, 40.0, 548.0, "A := [2, 1; 1, 3]"),
        (Math, 250.0, 548.0, "A^-1 ="),
        (Math, 470.0, 548.0, "|A| ="),
        (Text, 40.0, 620.0, "## Graphs"),
        (Plot, 40.0, 656.0, ""),
        (Math, 470.0, 680.0, "root(f(x), x, 3) ="),
        (Math, 470.0, 730.0, "deriv(f(x), x, 1) ="),
    ]);
    if let Some(r) = start.regions.iter_mut().find(|r| r.kind == Plot) {
        r.plot = Some(PlotSpec { x: "x".into(), ys: "f(x); 4 cos(x)".into(), xmin: "-2π".into(), xmax: "2π".into(), w: 400.0, h: 240.0, ..PlotSpec::default() });
    }
    let mut proj = sheet(&[
        (Text, 40.0, 24.0, "# Projectile motion\nA ball is thrown at speed v₀ and angle θ. Gravity g is built in."),
        (Math, 40.0, 100.0, "v_0 := 20 m/s"),
        (Math, 240.0, 100.0, "θ := 35 deg"),
        (Math, 40.0, 150.0, "t_f := 2 v_0 sin(θ)/g"),
        (Math, 330.0, 150.0, "t_f ="),
        (Math, 40.0, 214.0, "R := v_0^2 sin(2 θ)/g"),
        (Math, 330.0, 214.0, "R ="),
        (Math, 40.0, 270.0, "h(t) := v_0 sin(θ) t - g t^2/2"),
        (Math, 40.0, 320.0, "h(t_f/2) = m"),
        (Math, 40.0, 370.0, "t := 0 s, 0.1 s .. 0.6 s"),
        (Math, 300.0, 370.0, "h(t) ="),
        (Plot, 40.0, 420.0, ""),
    ]);
    if let Some(r) = proj.regions.iter_mut().find(|r| r.kind == Plot) {
        r.plot = Some(PlotSpec { x: "τ".into(), ys: "h(τ s)/m".into(), xmin: "0".into(), xmax: "t_f/s".into(), w: 420.0, h: 240.0, ..PlotSpec::default() });
    }
    let beam = sheet(&[
        (Text, 40.0, 24.0, "# Beam deflection\nSimply supported steel beam with a point load in the middle."),
        (Math, 40.0, 100.0, "L := 3 m"),
        (Math, 200.0, 100.0, "P := 12 kN"),
        (Math, 380.0, 100.0, "E := 200 GPa"),
        (Math, 40.0, 150.0, "I := 8.5e-6 m^4"),
        (Math, 40.0, 210.0, "δ := P L^3/(48 E I)"),
        (Math, 330.0, 210.0, "δ = mm"),
        (Math, 40.0, 280.0, "M_max := P L/4"),
        (Math, 330.0, 280.0, "M_max = kN m"),
        (Math, 40.0, 330.0, "c := 0.1 m"),
        (Math, 40.0, 380.0, "σ := M_max c/I"),
        (Math, 330.0, 380.0, "σ = MPa"),
        (Math, 40.0, 440.0, "ok := σ < 250 MPa"),
        (Math, 330.0, 440.0, "ok ="),
    ]);
    let mats = sheet(&[
        (Text, 40.0, 24.0, "# Solving a linear system\nSolve M·x = b with the inverse."),
        (Math, 40.0, 110.0, "M := [4, -2, 1; 3, 6, -4; 2, 1, 8]"),
        (Math, 40.0, 200.0, "b := [12; -25; 32]"),
        (Math, 40.0, 290.0, "x := M^-1 b"),
        (Math, 240.0, 290.0, "x ="),
        (Math, 40.0, 390.0, "det(M) ="),
        (Math, 240.0, 390.0, "M^T ="),
        (Math, 40.0, 490.0, "i := 0..4"),
        (Math, 240.0, 490.0, "i^2 ="),
    ]);
    vec![
        ("Getting started", start),
        ("Physics/Projectile motion", proj),
        ("Engineering/Beam deflection", beam),
        ("Math/Linear system", mats),
    ]
}

/// Fill an empty vault with the sample worksheets.
pub fn seed(vault: &Path) {
    let _ = std::fs::create_dir_all(vault);
    if !list(vault).is_empty() {
        return;
    }
    for (name, s) in samples() {
        let _ = save(&vault.join(format!("{name}.{EXT}")), &s);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn samples_calculate_cleanly() {
        for (name, s) in super::samples() {
            let c = crate::model::calculate(&s);
            for (id, r) in &c.results {
                let txt = &s.get(*id).unwrap().text;
                assert!(r.error.is_none(), "{name}: '{txt}' -> {:?}", r.error);
                if let Some(p) = &r.plot {
                    assert!(p.error.is_none() && !p.series.is_empty(), "{name}: plot -> {:?}", p.error);
                }
            }
        }
    }

    #[test]
    fn real_xmcd_files_import_and_calculate() {
        let ref_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../reference");
        for name in ["Быстр вал.xmcd", "детмаш.xmcd", "Турбина осевая.xmcd"] {
            let path = ref_dir.join(name);
            let sheet = super::load(&path).unwrap_or_else(|e| panic!("failed to load {name}: {e}"));
            assert!(!sheet.regions.is_empty(), "{name} should have regions");
            let calc = crate::model::calculate(&sheet);
            let shown_count = calc.results.values().filter(|r| r.shown.is_some()).count();
            let err_count = calc.results.values().filter(|r| r.error.is_some()).count();
            println!(
                "{name}: {} regions ({} vars, {} shown results, {} errors)",
                sheet.regions.len(),
                calc.vars.len(),
                shown_count,
                err_count
            );
            assert!(calc.vars.len() > 0, "{name} should define variables");
            assert!(shown_count > 0, "{name} should produce evaluated shown results");
        }
    }

    #[test]
    fn vault_lists_calc_and_xmcd() {
        let dir = std::env::temp_dir().join("calcnote_test_vault_xmcd");
        let _ = std::fs::remove_dir_all(&dir);
        let s = super::samples().into_iter().next().unwrap().1;
        super::save(&dir.join("a.calc"), &s).unwrap();
        super::save(&dir.join("b.xmcd"), &s).unwrap();
        let files = super::list(&dir);
        assert_eq!(files.len(), 2);
        let loaded = super::load(&dir.join("b.xmcd")).unwrap();
        assert_eq!(loaded.regions.len(), s.regions.len());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
