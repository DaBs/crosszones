use serde::{Deserialize, Serialize};

/// An action a hotkey (or a zone drop) performs.
///
/// Serialized as `{"action":"left-half"}`, `{"action":"apply-zone","zone_number":2}` or
/// `{"action":"activate-layout","layout_id":"..."}`. This is the format the frontend
/// sends and compares against, and the format stored in the hotkeys store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum LayoutAction {
    LeftHalf,
    RightHalf,
    CenterHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    FirstThird,
    CenterThird,
    LastThird,
    FirstTwoThirds,
    LastTwoThirds,
    Maximize,
    AlmostMaximize,
    MaximizeHeight,
    Smaller,
    Larger,
    Center,
    CenterProminently,
    Restore,
    NextDisplay,
    PreviousDisplay,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    FirstFourth,
    SecondFourth,
    ThirdFourth,
    LastFourth,
    FirstThreeFourths,
    LastThreeFourths,
    TopLeftSixth,
    TopCenterSixth,
    TopRightSixth,
    BottomLeftSixth,
    BottomCenterSixth,
    BottomRightSixth,
    TopLeftThird,
    TopRightThird,
    BottomLeftThird,
    BottomRightThird,
    ApplyZone { zone_number: u32 },
    ActivateLayout { layout_id: String },
}

impl LayoutAction {
    /// The action's name, as used in the serialized form (for example "left-half")
    pub fn name(&self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|value| value.get("action")?.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

/// Serializes an action in the format stored in the hotkeys store
pub fn serialize_stored_action(action: &LayoutAction) -> Result<String, String> {
    serde_json::to_string(action).map_err(|e| format!("Failed to serialize action: {}", e))
}

/// A hotkey action as read from the hotkeys store
#[derive(Debug, Clone, PartialEq)]
pub struct StoredAction {
    pub action: LayoutAction,
    /// True if the action was stored in the format of older versions (a plain action
    /// name such as "left-half"), and should be rewritten in the current format
    pub is_legacy: bool,
}

/// Parses an action from the hotkeys store. Accepts the current JSON format
/// (`{"action":"left-half"}`) as well as the plain action names stored by older versions.
pub fn parse_stored_action(value: &serde_json::Value) -> Result<StoredAction, String> {
    let stored = value
        .as_str()
        .ok_or_else(|| format!("Stored hotkey action is not a string: {}", value))?;

    if stored.trim_start().starts_with('{') {
        let action = serde_json::from_str(stored)
            .map_err(|e| format!("Invalid stored hotkey action {}: {}", stored, e))?;
        return Ok(StoredAction {
            action,
            is_legacy: false,
        });
    }

    let action = serde_json::from_value(serde_json::json!({ "action": stored }))
        .map_err(|e| format!("Unknown action {}: {}", stored, e))?;
    Ok(StoredAction {
        action,
        is_legacy: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_current_format() {
        let stored = json!(r#"{"action":"left-half"}"#);
        assert_eq!(
            parse_stored_action(&stored),
            Ok(StoredAction {
                action: LayoutAction::LeftHalf,
                is_legacy: false
            })
        );

        let stored = json!(r#"{"action":"apply-zone","zone_number":3}"#);
        assert_eq!(
            parse_stored_action(&stored).unwrap().action,
            LayoutAction::ApplyZone { zone_number: 3 }
        );

        let stored = json!(r#"{"action":"activate-layout","layout_id":"layout-1"}"#);
        assert_eq!(
            parse_stored_action(&stored).unwrap().action,
            LayoutAction::ActivateLayout {
                layout_id: "layout-1".to_string()
            }
        );
    }

    #[test]
    fn parses_legacy_plain_action_names() {
        let stored = json!("left-half");
        assert_eq!(
            parse_stored_action(&stored),
            Ok(StoredAction {
                action: LayoutAction::LeftHalf,
                is_legacy: true
            })
        );
    }

    #[test]
    fn rejects_invalid_values_without_panicking() {
        assert!(parse_stored_action(&json!("not-an-action")).is_err());
        assert!(parse_stored_action(&json!("{broken")).is_err());
        assert!(parse_stored_action(&json!(42)).is_err());
        assert!(parse_stored_action(&json!(r#"{"action":"apply-zone"}"#)).is_err());
    }

    #[test]
    fn serialized_actions_round_trip() {
        for action in [
            LayoutAction::RightHalf,
            LayoutAction::ApplyZone { zone_number: 7 },
            LayoutAction::ActivateLayout {
                layout_id: "layout-1".to_string(),
            },
        ] {
            let stored = serialize_stored_action(&action).unwrap();
            let parsed = parse_stored_action(&serde_json::Value::String(stored)).unwrap();
            assert_eq!(parsed.action, action);
            assert!(!parsed.is_legacy);
        }
    }

    #[test]
    fn serialized_format_matches_the_frontend() {
        // The frontend finds a hotkey's action by comparing these exact strings
        assert_eq!(
            serialize_stored_action(&LayoutAction::LeftHalf).unwrap(),
            r#"{"action":"left-half"}"#
        );
        assert_eq!(
            serialize_stored_action(&LayoutAction::ApplyZone { zone_number: 2 }).unwrap(),
            r#"{"action":"apply-zone","zone_number":2}"#
        );
        assert_eq!(
            serialize_stored_action(&LayoutAction::ActivateLayout {
                layout_id: "abc".to_string()
            })
            .unwrap(),
            r#"{"action":"activate-layout","layout_id":"abc"}"#
        );
    }
}
