use std::sync::LazyLock;

use super::{
    Anchor::{After, Beside, Calls, Holds, Sibling, Slot, Stored},
    Rule,
    Slots::{AtLeast, Exact},
    Source::Literal,
};

mod oreui;
mod player_render;
mod world_state;

pub static RULES: LazyLock<Vec<Rule>> =
    LazyLock::new(|| [CORE, oreui::RULES, player_render::RULES, world_state::RULES].concat());

const CORE: &[Rule] = &[
    Rule {
        class: "MinecraftGame",
        offset: 0,
        slots: AtLeast(3),
        shared: None,
        anchors: &[
            Slot {
                slot: 2,
                source: Literal("Main app outer update"),
            },
            Calls {
                slot: 1,
                source: Literal("ScreenLoad_Perf_Log.csv"),
                depth: 1,
            },
        ],
    },
    Rule {
        class: "SceneStack",
        offset: 0,
        slots: AtLeast(70),
        shared: None,
        anchors: &[Stored {
            source: Literal("/ServerContent"),
            depth: 1,
        }],
    },
    Rule {
        class: "UIScene",
        offset: 0,
        slots: Exact(93),
        shared: None,
        anchors: &[Slot {
            slot: 19,
            source: Literal("UIScene - render"),
        }],
    },
    Rule {
        class: "VisualTree",
        offset: 0,
        slots: Exact(15),
        shared: None,
        anchors: &[Stored {
            source: Literal("Background screen loading"),
            depth: 1,
        }],
    },
    Rule {
        class: "TextComponent",
        offset: 0,
        slots: Exact(18),
        shared: None,
        anchors: &[Slot {
            slot: 16,
            source: Literal("newline_refresh"),
        }],
    },
    Rule {
        class: "ToggleComponent",
        offset: 0,
        slots: Exact(16),
        shared: None,
        anchors: &[
            Slot {
                slot: 13,
                source: Literal("#toggle_state"),
            },
            Stored {
                source: Literal("#toggle_state"),
                depth: 0,
            },
        ],
    },
    Rule {
        class: "ButtonComponent",
        offset: 0,
        slots: Exact(16),
        shared: None,
        anchors: &[Stored {
            source: Literal("pressed_control"),
            depth: 1,
        }],
    },
    Rule {
        class: "ScrollViewComponent",
        offset: 0,
        slots: Exact(16),
        shared: None,
        anchors: &[
            Slot {
                slot: 12,
                source: Literal("#scroll_bar_visible"),
            },
            Stored {
                source: Literal("#scrollbar_hit_bottom"),
                depth: 0,
            },
        ],
    },
    Rule {
        class: "ContentLogFileEndPoint",
        offset: 0,
        slots: Exact(3),
        shared: Some(1),
        anchors: &[Slot {
            slot: 1,
            source: Literal(".txt"),
        }],
    },
    Rule {
        class: "ContentLogFileEndPoint",
        offset: 0x18,
        slots: Exact(5),
        shared: Some(2),
        anchors: &[Sibling {
            class: "ContentLogFileEndPoint",
            offset: 0,
        }],
    },
    Rule {
        class: "ToastManager",
        offset: 0,
        slots: Exact(5),
        shared: None,
        anchors: &[Slot {
            slot: 1,
            source: Literal("recipeToast.newUnlock.tts"),
        }],
    },
    Rule {
        class: "CameraAPI",
        offset: 0,
        slots: Exact(17),
        shared: None,
        anchors: &[Stored {
            source: Literal("ProfanityFilterSystem"),
            depth: 1,
        }],
    },
    Rule {
        class: "VanillaCameraAPI",
        offset: 0,
        slots: Exact(8),
        shared: None,
        anchors: &[
            After {
                class: "CameraAPI",
                offset: 0,
            },
            Stored {
                source: Literal("ProfanityFilterSystem"),
                depth: 1,
            },
        ],
    },
    Rule {
        class: "ClientInstance",
        offset: 0,
        slots: AtLeast(300),
        shared: None,
        anchors: &[
            Holds {
                source: Literal("virtual ClientInstance::requestLeaveGameAsync"),
            },
            Holds {
                source: Literal(
                    "virtual void __cdecl ClientInstance::requestLeaveGame(bool, bool)",
                ),
            },
        ],
    },
    Rule {
        class: "GuiData",
        offset: 0,
        slots: Exact(2),
        shared: None,
        anchors: &[
            Stored {
                source: Literal("ui_invert_overlay"),
                depth: 0,
            },
            Beside {
                offset: 8,
                slots: 21,
            },
        ],
    },
    Rule {
        class: "GuiData",
        offset: 8,
        slots: Exact(21),
        shared: None,
        anchors: &[Sibling {
            class: "GuiData",
            offset: 0,
        }],
    },
    Rule {
        class: "ServerInstance",
        offset: 0x38,
        slots: Exact(10),
        shared: None,
        anchors: &[Slot {
            slot: 1,
            source: Literal(
                "Level corruption detected, disconnecting clients and shutting down server\n",
            ),
        }],
    },
    Rule {
        class: "ServerInstance",
        offset: 0x18,
        slots: Exact(21),
        shared: None,
        anchors: &[Sibling {
            class: "ServerInstance",
            offset: 0x38,
        }],
    },
    Rule {
        class: "OreUI::View",
        offset: 0x18,
        slots: Exact(26),
        shared: None,
        anchors: &[Slot {
            slot: 7,
            source: Literal("core:routing:not-found"),
        }],
    },
    Rule {
        class: "OreUI::View",
        offset: 0,
        slots: AtLeast(24),
        shared: None,
        anchors: &[Sibling {
            class: "OreUI::View",
            offset: 0x18,
        }],
    },
];
