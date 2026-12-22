use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 6;
pub const DLL_NAME: &str = "bedrock_agent.dll";
pub const ENDPOINT_FILE: &str = "bedrock-agent.json";
pub const LOG_FILE: &str = "bedrock-agent.log";
pub const MAX_LINE: usize = 4096;

pub mod mouse {
    pub const LEFT: u32 = 0x01;
    pub const RIGHT: u32 = 0x02;
    pub const MIDDLE: u32 = 0x04;
    pub const BACK: u32 = 0x08;
    pub const FORWARD: u32 = 0x10;
    pub const ALL: u32 = 0x1f;
}

pub mod frames {
    pub const MAGIC: u32 = u32::from_le_bytes(*b"MCFR");
    pub const VERSION: u32 = 1;
    pub const PRESENT_RING: usize = 4096;
    pub const WRITING: u64 = u64::MAX;
    pub const SLOTS: u32 = 8;
    pub const ALIGN: u64 = 4096;

    pub mod format {
        pub const BGRA8: u32 = 0;
        pub const RGBA8: u32 = 1;
        pub const RGB10A2: u32 = 2;
    }

    pub mod state {
        pub const RUNNING: u32 = 1;
        pub const STOPPED: u32 = 2;
        pub const RESIZED: u32 = 3;
    }

    #[repr(C)]
    pub struct Header {
        pub magic: u32,
        pub version: u32,
        pub width: u32,
        pub height: u32,
        pub format: u32,
        pub slots: u32,
        pub slot_bytes: u64,
        pub pixels_offset: u64,
        pub written: u64,
        pub dropped: u64,
        pub presents: u64,
        pub state: u32,
        pub reserved: u32,
        pub present_ns: [u64; PRESENT_RING],
    }

    #[repr(C)]
    pub struct Slot {
        pub seq: u64,
        pub present_ns: u64,
        pub present: u64,
        pub reserved: u64,
    }

    pub const fn pixels_offset(slots: u32) -> u64 {
        let end = (size_of::<Header>() + slots as usize * size_of::<Slot>()) as u64;
        end.div_ceil(ALIGN) * ALIGN
    }

    pub const fn slot_bytes(width: u32, height: u32) -> u64 {
        (width as u64 * height as u64 * 4).div_ceil(ALIGN) * ALIGN
    }

    pub const fn file_size(width: u32, height: u32, slots: u32) -> u64 {
        pixels_offset(slots) + slots as u64 * slot_bytes(width, height)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashKind {
    Panic,
    AccessViolation,
    StackOverflow,
    Abort,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Hello {
        token: String,
        protocol: u32,
    },
    Status,
    Key {
        down: bool,
        vk: u8,
        scan: u8,
        extended: bool,
    },
    Char {
        code: u32,
    },
    Move {
        dx: i64,
        dy: i64,
    },
    Wheel {
        dx: i64,
        dy: i64,
    },
    Buttons {
        mask: u32,
    },
    Pointer {
        x: i64,
        y: i64,
    },
    PointerRelease,
    Reset,
    Crash {
        kind: CrashKind,
    },
    FramesStart {
        path: String,
        fps: u32,
        game_fps: u32,
    },
    FramesStop,
    InputLock {
        locked: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub protocol: u32,
    pub pid: u32,
    pub width: i32,
    pub height: i32,
    pub foreground: bool,
    pub game_active: bool,
    pub mouse_readings: u64,
    pub gameinput_versions: Vec<u32>,
    pub pointer: [i64; 2],
    pub pointer_override: bool,
    pub input_locked: bool,
    pub takeovers: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    Ok,
    Status(Status),
    Error { message: String },
}

pub fn encode<T: Serialize>(message: &T) -> String {
    let mut line = serde_json::to_string(message).expect("protocol messages always serialize");
    line.push('\n');
    line
}

pub fn decode<'a, T: Deserialize<'a>>(line: &'a str) -> Result<T, serde_json::Error> {
    serde_json::from_str(line.trim_end_matches(['\r', '\n']))
}

pub mod unstable {
    use serde::{Deserialize, Serialize};

    pub const PROTOCOL_VERSION: u32 = 7;
    pub const DLL_NAME: &str = "bedrock_unstable.dll";
    pub const ENDPOINT_FILE: &str = "bedrock-unstable.json";
    pub const LOG_FILE: &str = "bedrock-unstable.log";

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "cmd", rename_all = "snake_case")]
    pub enum Request {
        Hello {
            token: String,
            protocol: u32,
        },
        Status,
        ContentLog {
            since: u64,
            limit: u32,
        },
        Screens,
        UiTree {
            #[serde(default)]
            stack: Option<u64>,
            #[serde(default)]
            max_depth: Option<u32>,
            #[serde(default)]
            visible_only: bool,
        },
        Camera,
        Hud {
            #[serde(default)]
            chat_limit: Option<u32>,
        },
        WorldEntities {
            #[serde(default)]
            id: Option<i64>,
            #[serde(default)]
            player: Option<String>,
            #[serde(default)]
            radius: Option<f64>,
            #[serde(default)]
            entity_type: Option<String>,
            #[serde(default)]
            limit: Option<u32>,
        },
        WorldPlayer {
            #[serde(default)]
            name: Option<String>,
        },
        DynamicProperties {
            target: PropertyTarget,
            #[serde(default)]
            collection: Option<String>,
        },
        OreUi {
            #[serde(default)]
            url: Option<String>,
        },
        PlayerRender {
            #[serde(default)]
            wait_ms: Option<u32>,
            #[serde(default)]
            actor: Option<i64>,
        },
        Perf,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    pub enum PropertyTarget {
        World,
        Player {
            #[serde(default)]
            name: Option<String>,
        },
        Entity {
            id: i64,
        },
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum CapabilityState {
        Active,
        Pending,
        Unavailable,
        Failed,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Capability {
        pub name: String,
        pub state: CapabilityState,
        pub detail: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Build {
        pub version: Option<String>,
        pub timestamp: u32,
        pub image_size: u32,
        pub rtti_classes: usize,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Status {
        pub protocol: u32,
        pub pid: u32,
        pub build: Build,
        pub capabilities: Vec<Capability>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LogEntry {
        pub seq: u64,
        pub area: u32,
        pub level: u32,
        pub message: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct LogBatch {
        pub entries: Vec<LogEntry>,
        pub next: u64,
        pub dropped: u64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SceneStack {
        pub id: u64,
        pub screens: Vec<String>,
        pub frames_since_change: u64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UiNode {
        pub parent: Option<u32>,
        pub name: String,
        pub rect: [f32; 4],
        pub alpha: f32,
        pub visible: bool,
        pub enabled: bool,
        pub hover: bool,
        pub clips: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub components: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub checked: Option<bool>,
        pub child_count: u32,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct UiScreen {
        pub stack: u64,
        pub scene: String,
        pub nodes: Vec<UiNode>,
        pub truncated: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub detail: Option<String>,
        pub read_us: u64,
        pub fresh: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum Perspective {
        FirstPerson,
        ThirdPersonBack,
        ThirdPersonFront,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CameraView {
        pub position: [f32; 3],
        pub forward: [f32; 3],
        pub up: [f32; 3],
        pub fov: Option<f32>,
        pub aspect_ratio: Option<f32>,
        pub age_ms: u64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CameraState {
        pub perspective: Option<Perspective>,
        pub perspective_age_ms: Option<u64>,
        pub fov: Option<f32>,
        pub fov_age_ms: Option<u64>,
        pub view: Option<CameraView>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub detail: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Toast {
        pub seq: u64,
        pub at_ms: u64,
        pub kind: u32,
        pub title: String,
        pub subtitle: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub message_id: String,
        pub persistent: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct HudText {
        pub text: String,
        pub changed_ms: Option<u64>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ChatLine {
        pub kind: u32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub username: String,
        pub message: String,
        pub full: String,
        pub duration: f32,
        pub seen: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct HudState {
        pub toasts: Vec<Toast>,
        pub title: Option<HudText>,
        pub subtitle: Option<HudText>,
        pub actionbar: Option<HudText>,
        pub title_ticks: Option<[i32; 3]>,
        pub popup: Option<HudText>,
        pub tip: Option<HudText>,
        pub chat: Vec<ChatLine>,
        pub dead: Option<bool>,
        pub death_ticks: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub detail: Option<String>,
        pub fresh: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct OreUiElement {
        #[serde(default)]
        pub parent: Option<u32>,
        pub tag: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub focus_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub test_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub role: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub input_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub text: Option<String>,
        pub rect: [f32; 4],
        #[serde(default)]
        pub disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub checked: Option<bool>,
        #[serde(default)]
        pub scrolls: bool,
        #[serde(default)]
        pub focused: bool,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct OreUiView {
        #[serde(default)]
        pub url: String,
        #[serde(default)]
        pub href: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub title: String,
        #[serde(default)]
        pub state: u8,
        #[serde(default)]
        pub viewport: [f32; 2],
        #[serde(default)]
        pub elements: Vec<OreUiElement>,
        #[serde(default)]
        pub truncated: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub detail: Option<String>,
        #[serde(default)]
        pub read_us: u64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct AnimationPlayer {
        pub kind: String,
        pub name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub state: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub state_index: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub last_state_index: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub state_time: Option<f32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub animations: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Visits {
        pub count: u64,
        pub age_ms: u64,
        pub thread: u32,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct AnimationComponent {
        pub id: u64,
        pub group: u32,
        pub owner: u64,
        pub last_update_frame: i64,
        pub initialized: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub applied: Option<Visits>,
        pub read_age_ms: u64,
        pub read_us: u64,
        pub players: Vec<AnimationPlayer>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub children: Vec<AnimationComponent>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub detail: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PlayerRender {
        pub frame: i64,
        pub components: Vec<AnimationComponent>,
        pub visits_by_group: Vec<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub detail: Option<String>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct Perf {
        pub frame: Vec<[f32; 2]>,
        pub update: Vec<[f32; 2]>,
        pub game_update: Vec<[f32; 2]>,
        pub scene: Vec<[f32; 2]>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "reply", rename_all = "snake_case")]
    pub enum Reply {
        Ok,
        Status(Status),
        ContentLog(LogBatch),
        Screens { stacks: Vec<SceneStack> },
        UiTree { screens: Vec<UiScreen> },
        Camera(CameraState),
        Hud(HudState),
        Error { message: String },
        WorldEntities(EntitySnapshot),
        WorldPlayer(NativePlayer),
        DynamicProperties(PropertySnapshot),
        OreUi { views: Vec<OreUiView> },
        PlayerRender(PlayerRender),
        Perf(Perf),
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct NativeEntity {
        pub id: i64,
        pub type_id: Option<String>,
        pub name_tag: Option<String>,
        pub player: bool,
        pub dimension: Option<i32>,
        pub position: [f32; 3],
        pub rotation: Option<[f32; 2]>,
        pub health: Option<[f32; 2]>,
        pub distance: Option<f32>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct EntitySnapshot {
        pub tick: u64,
        pub centre: Option<NativeEntity>,
        pub entities: Vec<NativeEntity>,
        pub total: u32,
        pub skipped: u32,
        pub read_us: u64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct NativePlayer {
        pub tick: u64,
        pub entity: NativeEntity,
        pub hunger: Option<[f32; 2]>,
        pub saturation: Option<[f32; 2]>,
        pub selected_slot: Option<u8>,
        pub effects: Option<Vec<NativeEffect>>,
        pub players: u32,
        pub notes: Vec<String>,
        pub read_us: u64,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct NativeEffect {
        pub id: u32,
        pub amplifier: i32,
        pub duration: i32,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", content = "value", rename_all = "snake_case")]
    pub enum PropertyValue {
        Double(f64),
        Float(f32),
        Bool(bool),
        String(String),
        Vector([f32; 3]),
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Property {
        pub key: String,
        pub value: PropertyValue,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PropertyCollection {
        pub name: String,
        pub byte_count: u64,
        pub properties: Vec<Property>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PropertySnapshot {
        pub tick: u64,
        pub entity: Option<i64>,
        pub collections: Vec<PropertyCollection>,
        pub truncated: bool,
        pub read_us: u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_as_single_lines() {
        let requests = [
            Request::Hello {
                token: "t".into(),
                protocol: PROTOCOL_VERSION,
            },
            Request::Key {
                down: true,
                vk: 0x57,
                scan: 0x11,
                extended: false,
            },
            Request::Pointer { x: -1, y: 2 },
            Request::PointerRelease,
            Request::Crash {
                kind: CrashKind::StackOverflow,
            },
        ];
        for request in requests {
            let line = encode(&request);
            assert_eq!(line.matches('\n').count(), 1);
            assert_eq!(decode::<Request>(&line).unwrap(), request);
        }
    }

    #[test]
    fn unknown_commands_are_rejected() {
        assert!(decode::<Request>(r#"{"cmd":"format_disk"}"#).is_err());
    }

    #[test]
    fn ui_tree_requests_default_their_options() {
        assert_eq!(
            decode::<unstable::Request>(r#"{"cmd":"ui_tree"}"#).unwrap(),
            unstable::Request::UiTree {
                stack: None,
                max_depth: None,
                visible_only: false,
            }
        );
        let reply = unstable::Reply::UiTree {
            screens: vec![unstable::UiScreen {
                stack: 1,
                scene: "pause_screen".into(),
                nodes: vec![unstable::UiNode {
                    parent: None,
                    name: "root".into(),
                    rect: [0.0, 0.0, 400.0, 200.0],
                    alpha: 1.0,
                    visible: true,
                    enabled: true,
                    hover: false,
                    clips: false,
                    components: Vec::new(),
                    text: None,
                    checked: None,
                    child_count: 0,
                }],
                truncated: false,
                detail: None,
                read_us: 10,
                fresh: true,
            }],
        };
        let line = encode(&reply);
        assert!(!line.contains("components") && !line.contains("detail"));
        assert_eq!(decode::<unstable::Reply>(&line).unwrap(), reply);
    }
}
