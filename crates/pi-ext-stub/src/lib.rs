// Minimal stub for pi_ext to satisfy tca-tui's pi_interactive compilation
// Provides only the types that ViewState/Runtime reference; all are empty/dummy.
pub mod client {
    use serde::{Deserialize, Serialize};
    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HostUiRequest;
    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct HostUiResponse;
}
pub mod protocol {
    use serde::{Deserialize, Serialize};
    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct UiSlot { pub runs: Vec<Vec<StyledRun>>, pub overlay_options: Option<OverlaySpec> }
    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct StyledRun { pub text: String, pub style: Style }
    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct Style;
    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct OverlaySpec;
    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct Hyperlink { pub url: String }
}
pub mod sanitize {
    use super::protocol::UiSlot;
    use serde::{Deserialize, Serialize};
    #[derive(Clone, Debug, Default, Serialize, Deserialize)]
    pub struct SanitizedSlot(pub UiSlot);
    pub fn sanitize_slot(slot: &UiSlot) -> SanitizedSlot { SanitizedSlot(slot.clone()) }
}
pub mod adapters {
    #[derive(Clone, Debug)]
    pub struct ShortcutRegistration { pub id: String, pub label: String }
}
