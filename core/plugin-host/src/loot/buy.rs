//! What a profile buys of a vendor's ware, as RynthAi decides it for AutoVendor.

use pyreal_client_model::World;
use pyreal_primitives::ObjectId;

use super::{early_req, matches, Character, LootAction, Profile, Req, Rule};

impl Profile {
    /// What the profile says to buying `item`, a ware on a vendor's list: the first rule that
    /// surely matches it, when that is a Keep (`None`: all that can be paid for) or a Keep # rule.
    ///
    /// A rule that might match (it asks what only an appraisal tells, or what this client can't
    /// read of a ware) ends it with nothing bought when it is not a Keep rule, and lowers the count
    /// to its own when it is. So no more is ever bought than VTank would buy.
    #[must_use]
    pub fn purchase(
        &self,
        world: &World,
        ch: &Character,
        item: ObjectId,
    ) -> Option<(&Rule, Option<u32>)> {
        let appraised = world.appraisal.get(item).is_some();
        let mut cap: Option<u32> = None;
        'rules: for r in &self.rules {
            let mut sure = true;
            for q in &r.reqs {
                let met = match q {
                    Req::DamagePercent => Some(false),
                    // Pyreal's own requirements ask of an item held, not of a ware.
                    Req::Unsupported | Req::Pyreal(..) => None,
                    q if appraised => Some(matches(q, world, ch, item)),
                    q => early_req(q, world, ch, item),
                };
                match met {
                    Some(false) => continue 'rules,
                    None => sure = false,
                    Some(true) => {}
                }
            }
            let count = match r.action {
                LootAction::Keep => None,
                LootAction::KeepUpTo(n) => Some(u32::try_from(n.max(0)).unwrap_or(0)),
                _ => return None,
            };
            cap = match (cap, count) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if sure {
                return Some((r, cap));
            }
        }
        None
    }
}
