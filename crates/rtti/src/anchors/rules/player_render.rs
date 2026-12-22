// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/common/common/mc/world/actor/animation/AnimationComponent.h
// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/common/common/mc/world/actor/animation/ActorAnimationPlayer.h

use super::super::{
    Anchor::{Calls, Slot},
    Rule,
    Slots::Exact,
    Source::Literal,
};

pub const RULES: &[Rule] = &[
    Rule {
        class: "ClientAnimationComponent",
        offset: 0,
        slots: Exact(10),
        shared: None,
        anchors: &[Calls {
            slot: 3,
            source: Literal(
                "Error: detected loop in animation controller creation, trying to create an animation controller that already exists: {} ",
            ),
            depth: 2,
        }],
    },
    Rule {
        class: "ActorAnimationControllerPlayer",
        offset: 0,
        slots: Exact(11),
        shared: None,
        anchors: &[
            Slot {
                slot: 1,
                source: Literal(
                    "transitioning to a null animation - check your log to see if errors were found in that animation",
                ),
            },
            Calls {
                slot: 1,
                source: Literal(
                    "error: null/out-of-bounds animation controller state for index %d of %s with %d animations",
                ),
                depth: 1,
            },
        ],
    },
    Rule {
        class: "ActorAnimationControllerStatePlayer",
        offset: 0,
        slots: Exact(11),
        shared: None,
        anchors: &[Calls {
            slot: 1,
            source: Literal("error: null animation for animation %d of state %s of %s"),
            depth: 1,
        }],
    },
    Rule {
        class: "ActorSkeletalAnimationPlayer",
        offset: 0,
        slots: Exact(11),
        shared: None,
        anchors: &[Slot {
            slot: 3,
            source: Literal(
                "Animation component's bone orientations missing expected skeletal hierarchy index!?",
            ),
        }],
    },
];
