//! System-wide EQ presets through the free "Equalizer APO" driver (Spotify has no EQ API).
use std::path::PathBuf;

pub const PRESETS: [(&str, &str); 5] = [("flat", "Flat"), ("bass", "Bass boost"), ("vocal", "Vocal clarity"), ("electronic", "Electronic"), ("treble", "Treble boost")];

fn body(preset: &str) -> Option<&'static str> {
    Some(match preset {
        "flat" => "# Museek: flat\r\n",
        "bass" => "Preamp: -6 dB\r\nFilter: ON LSC Fc 100 Hz Gain 8 dB\r\n",
        "vocal" => "Preamp: -3 dB\r\nFilter: ON PK Fc 250 Hz Gain -2 dB Q 1\r\nFilter: ON PK Fc 3000 Hz Gain 3 dB Q 1\r\n",
        "electronic" => "Preamp: -5 dB\r\nFilter: ON LSC Fc 80 Hz Gain 5 dB\r\nFilter: ON HSC Fc 8000 Hz Gain 4 dB\r\n",
        "treble" => "Preamp: -4 dB\r\nFilter: ON HSC Fc 6000 Hz Gain 5 dB\r\n",
        _ => return None,
    })
}

fn config_dir() -> Option<PathBuf> {
    use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
    if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\EqualizerAPO") {
        if let Ok(p) = k.get_value::<String, _>("InstallPath") {
            let d = PathBuf::from(p).join("config");
            if d.is_dir() {
                return Some(d);
            }
        }
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(root) = std::env::var(var) {
            let d = PathBuf::from(root).join("EqualizerAPO").join("config");
            if d.is_dir() {
                return Some(d);
            }
        }
    }
    None
}

pub fn installed() -> bool {
    config_dir().is_some()
}

/// Returns (ok, message for the UI).
pub fn apply(preset: &str) -> (bool, String) {
    let Some(text) = body(preset) else { return (false, "Unknown preset.".into()) };
    let Some(dir) = config_dir() else {
        return (false, "Equalizer APO not found. Install it (free, sourceforge.net/projects/equalizerapo), enable it for your device in its Configurator, then pick a preset again.".into());
    };
    if let Err(e) = std::fs::write(dir.join("museek_eq.txt"), text) {
        return if e.kind() == std::io::ErrorKind::PermissionDenied {
            (false, format!("No permission to write {}. Run Museek as administrator once.", dir.display()))
        } else {
            (false, format!("Couldn't apply EQ: {e}"))
        };
    }
    let main = dir.join("config.txt");
    let existing = std::fs::read_to_string(&main).unwrap_or_default();
    if !existing.to_lowercase().contains("include: museek_eq.txt") {
        let sep = if existing.is_empty() || existing.ends_with('\n') { "" } else { "\r\n" };
        if let Err(e) = std::fs::write(&main, format!("{existing}{sep}Include: museek_eq.txt\r\n")) {
            return (false, format!("Couldn't update config.txt: {e}"));
        }
    }
    (true, if preset == "flat" { "EQ is flat (off).".into() } else { format!("EQ preset applied: {preset}. Affects all audio on your device.") })
}
