// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/common/common/mc/server/ServerLevel.h

use super::super::{Anchor::Holds, Rule, Slots::AtLeast, Source::Literal};

pub const RULES: &[Rule] = &[Rule {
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
}];
