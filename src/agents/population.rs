use serde::{Deserialize, Serialize};
/// Integer adaptations of simulator archetypes. This48h demand fixture is not a
/// claim to reproduce its many-month entry distribution or its economic commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Archetype {
    Human,
    Casual,
    Grinder,
    HighRoller,
    LongShot,
    SideBetFan,
    CrapsContract,
    BoostChaser,
    Inactive,
    Whale,
    LateEntrant,
    CoveredBook,
    Hedger,
    Splitter,
    Sniper,
    LongPending,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    pub name: String,
    pub account: u32,
    pub archetype: Archetype,
}
pub(super) fn archetype(index: usize) -> Archetype {
    const GROUPS: [(usize, Archetype); 16] = [
        (36, Archetype::Casual),
        (56, Archetype::Grinder),
        (62, Archetype::HighRoller),
        (63, Archetype::Whale),
        (73, Archetype::LateEntrant),
        (76, Archetype::CoveredBook),
        (79, Archetype::Hedger),
        (82, Archetype::Splitter),
        (84, Archetype::Sniper),
        (86, Archetype::LongPending),
        (89, Archetype::LongShot),
        (92, Archetype::SideBetFan),
        (95, Archetype::CrapsContract),
        (96, Archetype::BoostChaser),
        (100, Archetype::Inactive),
        (usize::MAX, Archetype::Inactive),
    ];
    GROUPS
        .iter()
        .find(|(end, _)| index % 100 < *end)
        .map_or(Archetype::Inactive, |(_, kind)| *kind)
}
