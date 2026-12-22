//! Picking a team member's mode while it is not running.
//!
//! An idle member has no runtime to list its modes, so the list comes from the
//! catalog its backend saved at its last handshake (`agent_metadata`), and the
//! choice is stored as the mode the member starts with.

use aionui_api_types::{AcpConfigOptionDto, AcpConfigSelectOptionDto};
use serde_json::Value;

/// The mode option an idle member offers, built from the saved catalog, with
/// `saved_mode` (the mode it will start with) as the current value.
///
/// `config_options` is preferred (it carries the option record); `available_modes`
/// is the fallback. `None` when neither lists a mode.
pub(crate) fn saved_mode_option(
    config_options: Option<&str>,
    available_modes: Option<&str>,
    saved_mode: Option<&str>,
) -> Option<AcpConfigOptionDto> {
    let mut option = config_options
        .and_then(mode_option_from_config_options)
        .or_else(|| available_modes.and_then(mode_option_from_available_modes))?;
    if option.options.is_empty() {
        return None;
    }
    option.current_value = saved_mode.and_then(|mode| catalog_value(&option, mode));
    Some(option)
}

/// The catalog's own value for `mode`: itself when listed, else the other
/// spelling of the codex full-access tier (`agent-full-access` / `full-access`).
pub(crate) fn catalog_value(option: &AcpConfigOptionDto, mode: &str) -> Option<String> {
    const SAME_TIER: [&str; 2] = ["agent-full-access", "full-access"];
    let mode = mode.trim();
    let listed = |value: &str| option.options.iter().any(|entry| entry.value == value);
    if listed(mode) {
        return Some(mode.to_owned());
    }
    if SAME_TIER.contains(&mode) {
        return SAME_TIER
            .iter()
            .find(|value| listed(value))
            .map(|value| (*value).to_owned());
    }
    None
}

fn mode_option_from_config_options(raw: &str) -> Option<AcpConfigOptionDto> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let options = value.get("config_options").unwrap_or(&value).as_array()?;
    let record = options.iter().find(|option| {
        option.get("category").and_then(Value::as_str) == Some("mode")
            || option.get("id").and_then(Value::as_str) == Some("mode")
    })?;
    let values = record
        .get("options")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|entry| {
            Some(AcpConfigSelectOptionDto {
                value: text(entry, "value")?,
                name: text(entry, "name"),
                label: text(entry, "label"),
                description: text(entry, "description"),
            })
        })
        .collect();
    Some(AcpConfigOptionDto {
        id: text(record, "id").unwrap_or_else(|| "mode".to_owned()),
        name: text(record, "name"),
        label: text(record, "label"),
        description: text(record, "description"),
        category: Some("mode".to_owned()),
        option_type: text(record, "type").unwrap_or_else(|| "select".to_owned()),
        current_value: None,
        options: values,
    })
}

fn mode_option_from_available_modes(raw: &str) -> Option<AcpConfigOptionDto> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let modes = value.get("available_modes").unwrap_or(&value).as_array()?;
    let values = modes
        .iter()
        .filter_map(|entry| {
            let id = entry.as_str().map(str::to_owned).or_else(|| text(entry, "id"))?;
            Some(AcpConfigSelectOptionDto {
                value: id,
                name: text(entry, "name"),
                label: None,
                description: text(entry, "description"),
            })
        })
        .collect();
    Some(AcpConfigOptionDto {
        id: "mode".to_owned(),
        name: Some("Mode".to_owned()),
        label: None,
        description: None,
        category: Some("mode".to_owned()),
        option_type: "select".to_owned(),
        current_value: None,
        options: values,
    })
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Shapes as saved in agent_metadata by codex 0.179 and agy (read from a
    // real AionUi database, 2026-12-21).
    const CODEX_CONFIG: &str = r#"[{"id":"mode","category":"mode","type":"select","currentValue":"full-access","options":[{"value":"read-only","name":"Read Only","description":"Read files."},{"value":"auto","name":"Default","description":"Ask outside the workspace."},{"value":"full-access","name":"Full Access","description":"No approval."}]},{"id":"model","category":"model","type":"select","options":[{"value":"gpt"}]}]"#;
    const AGY_MODES: &str = r#"{"available_modes":[{"id":"default","name":"Default","description":null},{"id":"plan","name":"Plan","description":"Research and plan only."},{"id":"yolo","name":"Full Auto","description":"Every tool runs."}]}"#;

    #[test]
    fn the_saved_config_option_gives_the_modes_and_the_start_mode() {
        let option = saved_mode_option(Some(CODEX_CONFIG), None, Some("auto")).expect("mode option");
        assert_eq!(option.id, "mode");
        assert_eq!(option.category.as_deref(), Some("mode"));
        let values: Vec<_> = option.options.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(values, ["read-only", "auto", "full-access"]);
        assert_eq!(option.options[1].name.as_deref(), Some("Default"));
        // The handshake's currentValue is not the member's mode: the saved one is.
        assert_eq!(option.current_value.as_deref(), Some("auto"));
    }

    #[test]
    fn the_canonical_full_access_seed_shows_as_the_catalog_value() {
        let option = saved_mode_option(Some(CODEX_CONFIG), None, Some("agent-full-access")).unwrap();
        assert_eq!(option.current_value.as_deref(), Some("full-access"));
    }

    #[test]
    fn available_modes_are_the_fallback() {
        let option = saved_mode_option(None, Some(AGY_MODES), Some("yolo")).unwrap();
        let values: Vec<_> = option.options.iter().map(|o| o.value.as_str()).collect();
        assert_eq!(values, ["default", "plan", "yolo"]);
        assert_eq!(option.current_value.as_deref(), Some("yolo"));
        assert_eq!(option.options[0].description, None);
    }

    #[test]
    fn an_unknown_or_missing_mode_has_no_current_value() {
        assert_eq!(
            saved_mode_option(Some(CODEX_CONFIG), None, Some("bypassPermissions"))
                .unwrap()
                .current_value,
            None
        );
        assert_eq!(
            saved_mode_option(Some(CODEX_CONFIG), None, None).unwrap().current_value,
            None
        );
    }

    #[test]
    fn no_catalog_means_no_option() {
        assert!(saved_mode_option(None, None, Some("auto")).is_none());
        assert!(saved_mode_option(Some("not json"), Some("[]"), None).is_none());
        assert!(saved_mode_option(Some(r#"[{"id":"model","options":[]}]"#), None, None).is_none());
    }
}
