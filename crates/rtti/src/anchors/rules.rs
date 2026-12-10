//! The anchor rules for every class the unstable layer hooks.
//!
//! Slot numbers and exact counts come from LeviLamina's headers, and the
//! capabilities check the same ones. Classes that may gain virtuals between
//! game versions ask for at least the slots their anchors need, and their
//! capabilities find what they use inside the vtable instead of at a fixed
//! slot. The strings are literals the public game shows or logs, profiler
//! scope names and the names of the systems a module registers.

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

/// Every rule, in the order `resolve` reports them.
pub static RULES: LazyLock<Vec<Rule>> =
    LazyLock::new(|| [CORE, oreui::RULES, player_render::RULES, world_state::RULES].concat());

/// The rules for the capabilities that predate the per-capability files.
const CORE: &[Rule] = &[
    // `IMinecraftGame` may gain virtuals between game versions; the anchors
    // need slots up to `update()` (2), which names its profiler scope.
    // `initialize()` (1) sets up the performance logs.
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
    // `ISceneStack` declares 70 virtuals in LeviLamina's 1.26.60 header and
    // may gain more. `ClientInstance`'s initialisation, the one user of the
    // `/ServerContent` path, constructs the stacks; among what it stores,
    // only `SceneStack` has that many slots.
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
    // `render()` (19) names its profiler scope.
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
    // The screen controller that loads screens in the background builds
    // their visual trees.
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
    // The rule expects the UI control factory to read each component's JSON
    // properties, then call the component's constructor, which stores its
    // vtable.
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
        // Its wrapper templates can share `log`; the capability hooks them all.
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
    // The client game module's setup registers its systems, the profanity
    // filter's among them, and creates the camera APIs through a helper it
    // calls. `CameraAPI` is the only 17-slot vtable that helper stores.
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
    // Defined in the same source file, so its vtable follows `CameraAPI`'s;
    // the same helper stores it.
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
    // `IClientInstance` changes between game versions: LeviLamina's 1.26.60
    // header declares 419 virtuals, and the public 1.26.70 build has fewer.
    // `requestLeaveGameAsync()` and `requestLeaveGame()` name their profiler
    // scopes; the slots move, so the anchors only ask that the vtable holds
    // them.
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
    // The `GameCallbacks` subobject: 10 slots in LeviLamina's header.
    // `onLevelCorrupt()` (1) logs why it shuts the server down.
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
    // The `AppPlatformListener` subobject: 21 slots in LeviLamina's header,
    // stored beside `GameCallbacks`.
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
    // The `cohtml::IViewListener` subobject: 26 slots in LeviLamina's header.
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
    // `OreUI::IView`: 24 slots in LeviLamina's header; `View` may add its own.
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
