//! Risk classification, live Optimization Score (0..=100), and JSON profile export/import
//! for the Speed page (inspired by RyTuneX, pure logic with unit tests).
use super::{Id, State};
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Risk {
    Safe,
    Moderate,
    Caution,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Risk::Safe => t!("Безопасно", "Safe", id: "Aman"),
            Risk::Moderate => t!("Умеренно", "Moderate", id: "Sedang"),
            Risk::Caution => t!("Осторожно", "Caution", id: "Hati-hati"),
        }
    }

    /// Optional heat indicator `(value, max)` for the Risk cell (`None` = calm/green).
    pub fn heat(self) -> Option<(f64, f64)> {
        match self {
            Risk::Safe => None,
            Risk::Moderate => Some((0.5, 1.0)),
            Risk::Caution => Some((0.95, 1.0)),
        }
    }
}

pub fn risk(id: Id) -> Risk {
    match id {
        Id::MemNow | Id::MemAuto | Id::Calm | Id::Ntfs | Id::Dns | Id::Background => Risk::Safe,
        Id::Game | Id::Work | Id::Shell | Id::Updaters | Id::Defender => Risk::Moderate,
        Id::Vbs => Risk::Caution,
    }
}

/// Persistent tweaks scored for the 0..=100 Optimization Score.
/// Deliberately excludes one-shot actions (`MemNow`), temporary profiles (`Game`/`Work`),
/// and `Caution` security trade-offs (`Vbs`).
const SCORED: [(Id, u32); 8] = [
    (Id::MemAuto, 15),
    (Id::Calm, 15),
    (Id::Background, 15),
    (Id::Ntfs, 10),
    (Id::Dns, 10),
    (Id::Shell, 15),
    (Id::Updaters, 10),
    (Id::Defender, 10),
];

pub fn score(states: &[(Id, bool)]) -> u32 {
    let mut got = 0u32;
    let mut max = 0u32;
    for &(id, weight) in &SCORED {
        max += weight;
        if states.iter().any(|&(k, on)| k == id && on) {
            got += weight;
        }
    }
    if max == 0 { 0 } else { (got * 100 + max / 2) / max }
}

pub fn current_score(is_admin: bool) -> u32 {
    let states: Vec<(Id, bool)> = SCORED
        .iter()
        .map(|&(id, _)| {
            let on = matches!(super::state(id, is_admin), State::On | State::AlreadySet);
            (id, on)
        })
        .collect();
    score(&states)
}

pub fn profile_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("WinRust").join("rtaskmgr-speed-profile.json"))
}

pub fn encode_json(enabled_keys: &[&str], opt_score: u32) -> String {
    let mut out = String::from("{\n  \"version\": 1,\n");
    out.push_str(&format!("  \"score\": {opt_score},\n"));
    out.push_str("  \"enabled\": [\n");
    for (i, k) in enabled_keys.iter().enumerate() {
        let comma = if i + 1 < enabled_keys.len() { "," } else { "" };
        out.push_str(&format!("    \"{k}\"{comma}\n"));
    }
    out.push_str("  ]\n}\n");
    out
}

pub fn decode_json(text: &str) -> Result<Vec<Id>, String> {
    let start = text.find("\"enabled\"").ok_or_else(|| "missing \"enabled\" array".to_string())?;
    let after_key = &text[start..];
    let lb = after_key.find('[').ok_or_else(|| "missing '[' in \"enabled\"".to_string())?;
    let rb = after_key[lb..].find(']').ok_or_else(|| "missing ']' in \"enabled\"".to_string())?;
    let body = &after_key[lb + 1..lb + rb];
    let mut ids = Vec::new();
    for raw in body.split(',') {
        let key = raw.trim().trim_matches('"');
        if key.is_empty() {
            continue;
        }
        if let Some(id) = Id::from_key(key)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    Ok(ids)
}

pub fn export_profile(is_admin: bool) -> Result<PathBuf, String> {
    let path = profile_path().ok_or_else(|| "APPDATA is not set".to_string())?;
    let enabled: Vec<&str> = SCORED
        .iter()
        .filter(|&&(id, _)| matches!(super::state(id, is_admin), State::On | State::AlreadySet))
        .map(|&(id, _)| id.key())
        .collect();
    let json = encode_json(&enabled, current_score(is_admin));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn import_profile(is_admin: bool, donors: Vec<u32>) -> Result<(PathBuf, usize), String> {
    let path = profile_path().ok_or_else(|| "APPDATA is not set".to_string())?;
    if !is_admin {
        return Err(t!("нужны права администратора", "administrator rights required", id: "butuh hak Administrator").into());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let ids = decode_json(&text)?;
    let mut started = 0usize;
    for id in ids {
        if id == Id::MemNow {
            continue;
        }
        if matches!(super::state(id, is_admin), State::Off) && super::start(id, true, donors.clone()).is_ok() {
            started += 1;
        }
    }
    Ok((path, started))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_levels_classify_vbs_as_caution_and_mem_as_safe() {
        assert_eq!(risk(Id::MemAuto), Risk::Safe);
        assert_eq!(risk(Id::Calm), Risk::Safe);
        assert_eq!(risk(Id::Shell), Risk::Moderate);
        assert_eq!(risk(Id::Vbs), Risk::Caution);
        assert_eq!(risk(Id::MemAuto).heat(), None);
        assert!(risk(Id::Vbs).heat().is_some());
    }

    #[test]
    fn score_tracks_persistent_tweaks_and_ignores_vbs() {
        assert_eq!(score(&[]), 0);
        assert_eq!(score(&[(Id::Vbs, true)]), 0);
        let all: Vec<(Id, bool)> = SCORED.iter().map(|&(id, _)| (id, true)).collect();
        assert_eq!(score(&all), 100);
        assert_eq!(score(&[(Id::MemAuto, true), (Id::Calm, true)]), 30);
    }

    #[test]
    fn json_roundtrips_known_keys_and_ignores_unknown() {
        let json = encode_json(&["memauto", "calm", "ntfs"], 40);
        assert_eq!(decode_json(&json).unwrap(), vec![Id::MemAuto, Id::Calm, Id::Ntfs]);
        let mixed = r#"{ "version": 1, "enabled": ["dns", "unknown_key", "dns", "calm"] }"#;
        assert_eq!(decode_json(mixed).unwrap(), vec![Id::Dns, Id::Calm]);
        assert!(decode_json("{}").is_err());
    }
}
