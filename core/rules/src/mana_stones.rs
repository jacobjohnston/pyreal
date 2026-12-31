//! The Mana Stones vendors sell: the stones that drain an item and refill others, and the Mana
//! Charges sold filled. None of them stack.

use pyreal_primitives::EraId;

/// One kind of Mana Stone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManaStone {
    pub wcid: u32,
    pub name: &'static str,
    pub icon: u32,
    /// Its icon in November 1999, for the kinds sold then.
    pub launch_icon: Option<u32>,
    /// A Mana Charge: sold filled and used up in one use.
    pub charge: bool,
}

const fn stone(wcid: u32, name: &'static str, icon: u32, launch_icon: Option<u32>) -> ManaStone {
    ManaStone {
        wcid,
        name,
        icon,
        launch_icon,
        charge: false,
    }
}

const fn charge(wcid: u32, name: &'static str, icon: u32, launch_icon: Option<u32>) -> ManaStone {
    ManaStone {
        wcid,
        name,
        icon,
        launch_icon,
        charge: true,
    }
}

/// Every kind sold, the stones by how much they draw and then the charges by the mana they hold.
pub const MANA_STONES: [ManaStone; 14] = [
    stone(27331, "Minor Mana Stone", 0x0600_32CE, None),
    stone(2434, "Lesser Mana Stone", 0x0600_32CF, Some(0x0600_1422)),
    stone(2435, "Mana Stone", 0x0600_32D0, Some(0x0600_1422)),
    stone(27330, "Moderate Mana Stone", 0x0600_32D1, None),
    stone(2436, "Greater Mana Stone", 0x0600_32D3, Some(0x0600_194E)),
    stone(27328, "Major Mana Stone", 0x0600_32D4, None),
    charge(4612, "Tiny Mana Charge", 0x0600_32D2, Some(0x0600_1422)),
    charge(4613, "Small Mana Charge", 0x0600_32C9, Some(0x0600_1422)),
    charge(4614, "Moderate Mana Charge", 0x0600_32CA, Some(0x0600_1422)),
    charge(4615, "High Mana Charge", 0x0600_32CB, Some(0x0600_194E)),
    charge(4616, "Great Mana Charge", 0x0600_32CC, Some(0x0600_194E)),
    charge(20179, "Superb Mana Charge", 0x0600_32CD, None),
    charge(9060, "Titan Mana Charge", 0x0600_3332, None),
    charge(27329, "Massive Mana Charge", 0x0600_3333, None),
];

/// The kinds sold in `era`, each with its icon there.
pub fn of_era(era: EraId) -> impl Iterator<Item = ManaStone> {
    MANA_STONES.into_iter().filter_map(move |s| match era {
        EraId::Launch => s.launch_icon.map(|icon| ManaStone { icon, ..s }),
        EraId::Infiltration | EraId::Eor => Some(s),
    })
}

/// The kind of class `wcid`, if vendors sell it.
#[must_use]
pub fn of_class(wcid: u32) -> Option<ManaStone> {
    MANA_STONES.into_iter().find(|s| s.wcid == wcid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_sells_eight_kinds_with_their_first_icons_and_later_eras_fourteen() {
        let launch: Vec<_> = of_era(EraId::Launch).collect();
        assert_eq!(
            launch.iter().map(|s| s.wcid).collect::<Vec<_>>(),
            [2434, 2435, 2436, 4612, 4613, 4614, 4615, 4616]
        );
        assert!(launch
            .iter()
            .all(|s| [0x0600_1422, 0x0600_194E].contains(&s.icon)));
        for era in [EraId::Infiltration, EraId::Eor] {
            assert_eq!(of_era(era).count(), 14);
        }
        assert_eq!(of_class(9060).map(|s| s.name), Some("Titan Mana Charge"));
        assert_eq!(of_class(691), None);
    }
}
