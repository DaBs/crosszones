use serde::{Deserialize, Serialize};

// Define the layout action types
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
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
    ApplyZone(u32),
    ActivateLayout(String),
}

// Wrapper structure for consistent JSON format with action field
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionPayload {
    pub action: String, // The action type in kebab-case
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone_number: Option<u32>, // For ApplyZone
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_id: Option<String>, // For ActivateLayout
}

impl TryFrom<ActionPayload> for LayoutAction {
    type Error = String;

    fn try_from(payload: ActionPayload) -> Result<Self, Self::Error> {
        // Handle special cases with associated data
        match payload.action.as_str() {
            "apply-zone" => {
                if let Some(zone_num) = payload.zone_number {
                    Ok(LayoutAction::ApplyZone(zone_num))
                } else {
                    Err("apply-zone action requires zone_number".to_string())
                }
            }
            "activate-layout" => {
                if let Some(layout_id) = payload.layout_id {
                    Ok(LayoutAction::ActivateLayout(layout_id))
                } else {
                    Err("activate-layout action requires layout_id".to_string())
                }
            }
            // For simple variants, use serde to deserialize the action string
            action_str => {
                serde_json::from_str(&format!("\"{}\"", action_str))
                    .map_err(|e| format!("Unknown action: {}", e))
            }
        }
    }
}


// TODO: This is smelly in how it serializes and deserializes. It should be replaced with better serde serialization if possible.
impl TryFrom<LayoutAction> for ActionPayload {
    type Error = String;

    fn try_from(action: LayoutAction) -> Result<Self, Self::Error> {
        // Serialize the enum to JSON and parse it
        let json_str = serde_json::to_string(&action).map_err(|e| format!("Failed to serialize action: {}", e))?;
        
        // Try to parse as a simple string variant first
        if let Ok(action_name) = serde_json::from_str::<String>(&json_str) {
            return Ok(ActionPayload { action: action_name, zone_number: None, layout_id: None });
        }
        
        // Otherwise, it's an object variant - parse it
        let json_value: serde_json::Value = serde_json::from_str(&json_str).map_err(|e| format!("Failed to parse action: {}", e))?;
        let obj = json_value.as_object().ok_or("Failed to get object from action")?;
        
        // Get the first (and only) key-value pair
        let (action_name, value) = obj.iter().next().ok_or("Failed to get action name")?;
        
        match action_name.as_str() {
            "apply-zone" => Ok(ActionPayload {
                action: "apply-zone".to_string(),
                zone_number: value.as_u64().map(|v| v as u32),
                layout_id: None,
            }),
            "activate-layout" => Ok(ActionPayload {
                action: "activate-layout".to_string(),
                zone_number: None,
                layout_id: value.as_str().map(|s| s.to_string()),
            }),
            _ => Err(format!("Unexpected action variant: {}", action_name)),
        }
    }
}

/// Serializes an action in the format stored in the hotkeys store (ActionPayload JSON)
pub fn serialize_stored_action(action: LayoutAction) -> Result<String, String> {
    let payload: ActionPayload = action.try_into()?;
    serde_json::to_string(&payload).map_err(|e| format!("Failed to serialize action: {}", e))
}

/// A hotkey action as read from the hotkeys store
#[derive(Debug, Clone, PartialEq)]
pub struct StoredAction {
    pub action: LayoutAction,
    /// True if the action was stored in the format of older versions (a plain action
    /// name such as "left-half"), and should be rewritten in the current format
    pub is_legacy: bool,
}

/// Parses an action from the hotkeys store. Accepts the current ActionPayload JSON format
/// (`{"action":"left-half"}`) as well as the plain action names stored by older versions.
pub fn parse_stored_action(value: &serde_json::Value) -> Result<StoredAction, String> {
    let stored = value
        .as_str()
        .ok_or_else(|| format!("Stored hotkey action is not a string: {}", value))?;

    if stored.trim_start().starts_with('{') {
        let payload: ActionPayload = serde_json::from_str(stored)
            .map_err(|e| format!("Invalid stored hotkey action {}: {}", stored, e))?;
        return Ok(StoredAction {
            action: payload.try_into()?,
            is_legacy: false,
        });
    }

    let payload = ActionPayload {
        action: stored.to_string(),
        zone_number: None,
        layout_id: None,
    };
    Ok(StoredAction {
        action: payload.try_into()?,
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
        assert_eq!(parse_stored_action(&stored).unwrap().action, LayoutAction::ApplyZone(3));

        let stored = json!(r#"{"action":"activate-layout","layout_id":"layout-1"}"#);
        assert_eq!(
            parse_stored_action(&stored).unwrap().action,
            LayoutAction::ActivateLayout("layout-1".to_string())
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
            LayoutAction::ApplyZone(7),
            LayoutAction::ActivateLayout("layout-1".to_string()),
        ] {
            let stored = serialize_stored_action(action.clone()).unwrap();
            let parsed = parse_stored_action(&serde_json::Value::String(stored)).unwrap();
            assert_eq!(parsed.action, action);
            assert!(!parsed.is_legacy);
        }
    }

    #[test]
    fn serialized_format_matches_the_frontend() {
        // The frontend finds a hotkey's action by comparing these exact strings
        assert_eq!(
            serialize_stored_action(LayoutAction::LeftHalf).unwrap(),
            r#"{"action":"left-half"}"#
        );
        assert_eq!(
            serialize_stored_action(LayoutAction::ApplyZone(2)).unwrap(),
            r#"{"action":"apply-zone","zone_number":2}"#
        );
        assert_eq!(
            serialize_stored_action(LayoutAction::ActivateLayout("abc".to_string())).unwrap(),
            r#"{"action":"activate-layout","layout_id":"abc"}"#
        );
    }
}
