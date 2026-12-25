//! Approval that is bound to the call it was granted for, spent once, and dies on a timer.
//!
//! An approval that is only a graph node authorises a *shape*, and a worker selects the arguments. So the
//! grant records the hash of the exact call it was granted for and the session it was granted to, and the
//! store removes it the moment it is spent. Between the three, an approval for a benign call cannot be
//! redirected at a different one, cannot be replayed, cannot cross into another session, and a grant nobody
//! spends is collected by the sweep that runs on the next grant rather than living for the session.

use crate::monitor::deny::Deny;
use std::collections::HashMap;
use std::fmt;

/// What a worker presents to spend an approval.
///
/// The id is unguessable and single use, so it is not a capability the monitor wants in a log line. Its
/// `Debug` is redacted for the same reason [`SessionToken`](crate::monitor::SessionToken)'s is: a struct
/// printed by a panic message or a test failure is not a place a secret should survive.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ApprovalId(String);

impl ApprovalId {
    pub(crate) fn new(hex: String) -> ApprovalId {
        ApprovalId(hex)
    }

    /// The id as the worker presents it. Read it once, hand it over, do not log it.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApprovalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApprovalId(<redacted>)")
    }
}

/// What a grant is bound to.
#[derive(Debug)]
struct Grant {
    session: String,
    call: String,
    expires_ms: u64,
}

/// The grants in flight for one monitor.
#[derive(Debug, Default)]
pub(crate) struct Approvals {
    grants: HashMap<String, Grant>,
}

impl Approvals {
    /// Record a grant for one call in one session, and return the id the worker will present.
    ///
    /// Expired grants are swept here rather than on a timer: a grant that nobody spent is dead weight, and
    /// the moment the approver asks for another is the moment the store is known to be in use.
    pub(crate) fn grant(
        &mut self,
        id: String,
        session: &str,
        call: &str,
        now_ms: u64,
        ttl_ms: u64,
    ) -> ApprovalId {
        self.grants.retain(|_, grant| grant.expires_ms > now_ms);
        self.grants.insert(
            id.clone(),
            Grant {
                session: session.to_string(),
                call: call.to_string(),
                expires_ms: now_ms.saturating_add(ttl_ms),
            },
        );
        ApprovalId::new(id)
    }

    /// Spend a grant, or say why not.
    ///
    /// The removal is the spend: the caller holds the store's lock across the decision, so two calls cannot
    /// both find the grant and both take it. A grant presented for the wrong session or the wrong call is
    /// refused and *kept*, because burning an approval on a mistyped argument would let anyone who can
    /// guess the id mount a denial of service against the call it was granted for.
    pub(crate) fn consume(
        &mut self,
        presented: Option<&str>,
        session: &str,
        call: &str,
        now_ms: u64,
    ) -> Result<(), Deny> {
        let Some(id) = presented else {
            return Err(Deny::TransitionDenied);
        };
        let Some(grant) = self.grants.get(id) else {
            return Err(Deny::TransitionDenied);
        };
        if grant.session != session || grant.call != call {
            return Err(Deny::TransitionDenied);
        }
        if now_ms >= grant.expires_ms {
            self.grants.remove(id);
            return Err(Deny::TransitionDenied);
        }
        self.grants.remove(id);
        Ok(())
    }
}
