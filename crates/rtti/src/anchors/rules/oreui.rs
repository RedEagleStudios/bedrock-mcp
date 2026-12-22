// https://github.com/LiteLDev/LeviLamina/blob/f77f0159e1b104022b2ccdc8b6143557149fe412/src/client/common/mc/client/gui/oreui/EmptyLogHandler.h

use super::super::{
    Anchor::{Slot, Stored},
    Rule,
    Slots::Exact,
    Source::Import,
};

pub const RULES: &[Rule] = &[Rule {
    class: "OreUI::EmptyLogHandler",
    offset: 0,
    slots: Exact(2),
    shared: None,
    anchors: &[
        Stored {
            source: Import("??0ILogHandler@Logging@cohtml@@QEAA@XZ"),
            depth: 0,
        },
        Slot {
            slot: 0,
            source: Import("??1ILogHandler@Logging@cohtml@@UEAA@XZ"),
        },
    ],
}];
