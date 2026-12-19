//! The Meta editor's "Set current" text for the Landblock == and Landcell == conditions, RynthCore's
//! `MetaLocation`.
//!
//! RynthAi reads Landblock == as hex, shifts a value above FFFF down 16 bits (metaf and VTank write
//! all 8 digits, "A9B40000") and compares it with the cell id shifted down 16 bits. It reads
//! Landcell == as hex and compares it with the whole cell id ("A9B4001C"). So "Set current" writes 8
//! upper-case hex digits, the form the field hints show, the landblock with its low word zeroed and
//! the landcell as it is.

/// The position text of the conditions that take one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MetaLocation;

impl MetaLocation {
    /// The condition numbers that take a position.
    pub(crate) const LANDBLOCK_CONDITION: i32 = 16;
    pub(crate) const LANDCELL_CONDITION: i32 = 17;

    /// True for Landblock == and Landcell ==.
    #[must_use]
    pub(crate) fn takes_position(condition: i32) -> bool {
        condition == Self::LANDBLOCK_CONDITION || condition == Self::LANDCELL_CONDITION
    }

    /// "A9B40000", the landblock of the cell.
    #[must_use]
    pub(crate) fn landblock_text(cell_id: u32) -> String {
        format!("{:08X}", cell_id & 0xFFFF_0000)
    }

    /// "A9B4001C", the whole cell id.
    #[must_use]
    pub(crate) fn landcell_text(cell_id: u32) -> String {
        format!("{cell_id:08X}")
    }

    /// The text for the condition at the cell, or none for other conditions.
    #[must_use]
    pub(crate) fn text(condition: i32, cell_id: u32) -> Option<String> {
        match condition {
            Self::LANDBLOCK_CONDITION => Some(Self::landblock_text(cell_id)),
            Self::LANDCELL_CONDITION => Some(Self::landcell_text(cell_id)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_current_writes_eight_upper_case_hex_digits() {
        assert_eq!(
            MetaLocation::text(16, 0xA9B4_001C).as_deref(),
            Some("A9B40000")
        );
        assert_eq!(
            MetaLocation::text(17, 0xA9B4_001C).as_deref(),
            Some("A9B4001C")
        );
        assert_eq!(
            MetaLocation::text(17, 0x0001_0100).as_deref(),
            Some("00010100")
        );
        assert_eq!(MetaLocation::text(5, 0xA9B4_001C), None);
        assert!(MetaLocation::takes_position(16) && MetaLocation::takes_position(17));
        assert!(!MetaLocation::takes_position(15));
    }
}
