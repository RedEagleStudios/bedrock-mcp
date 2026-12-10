//! Anchor rules for the `world_state` capability's classes.

use super::super::{Anchor::Holds, Rule, Slots::AtLeast, Source::Literal};

pub const RULES: &[Rule] = &[
    // `ServerLevel` may gain virtuals between game versions, so its slots
    // move: LeviLamina's headers give `ILevel` 405 virtuals and `Level` 5 more.
    // `_subTick` names its profiler scope and watches the dynamic properties
    // saved each minute, which the capability reads.
    Rule {
        class: "ServerLevel",
        offset: 0,
        slots: AtLeast(410),
        shared: None,
        anchors: &[
            Holds {
                source: Literal("Server Level - tick"),
            },
            Holds {
                source: Literal(
                    "%.2f MB of dynamic properties were saved during the last minute, exceeding the %d MB threshold.",
                ),
            },
        ],
    },
];
