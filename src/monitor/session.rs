//! What the worker is given, what the monitor holds, and the three seams a deployment fills.
//!
//! The split this module encodes is the one that makes interception a capability rather than a courtesy.
//! A session has two halves: a [`SessionId`], which is safe to log, and a [`SessionToken`], which is not,
//! has no `Display`, and prints as `<redacted>` under `Debug`. The upstream credentials live in a
//! [`Credential`] whose field is private, which has no public constructor, which prints redacted, and which
//! only the monitor ever names: the worker's whole surface is a frame going in and a frame coming out, so
//! there is no method for it to call that would hand a key over.

use crate::hex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Domain tag for the digest a token is looked up by.
pub(crate) const SESSION_TAG: &[u8] = b"specfence.monitor.session.v1\0";

/// The bytes a session token is minted from. 256 bits, so guessing one is not a search anybody runs.
pub const TOKEN_BYTES: usize = 32;

/// The loggable half of a session. It is derived from the token rather than the token itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionId(String);

impl SessionId {
    pub(crate) fn new(hex: String) -> SessionId {
        SessionId(hex)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The secret half of a session, handed to the worker once and never written down.
///
/// There is deliberately no `Display`, so a format string cannot print it, and `Debug` is redacted, so a
/// panic message or a failing assertion cannot either. The deployment reads it once through
/// [`reveal`](SessionToken::reveal) and passes it over the session socket; putting it in an environment
/// variable or an argument would put it in the process listing, which is where this type's whole point
/// would be lost.
///
/// The absence of `Display` is a property the compiler enforces rather than a convention:
///
/// ```compile_fail
/// use specfence::monitor::SessionToken;
/// let token: SessionToken = unimplemented!();
/// let line = format!("{token}");
/// ```
///
/// `Debug` is the one formatter it has, and it is redacted:
///
/// ```no_run
/// # use specfence::monitor::SessionToken;
/// # let token: SessionToken = unimplemented!();
/// assert_eq!(format!("{token:?}"), "SessionToken(<redacted>)");
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct SessionToken(String);

impl SessionToken {
    pub(crate) fn new(hex: String) -> SessionToken {
        SessionToken(hex)
    }


    /// The token's hex. Hand it to the worker over the socket the session already trusts.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SessionToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionToken(<redacted>)")
    }
}

/// The key a session's token is found by.
///
/// The monitor keeps this rather than the token: a process that can read the monitor's memory learns a
/// digest, and a digest of 256 bits of entropy is not a token anybody recovers.
pub(crate) fn token_digest(token: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(SESSION_TAG);
    digest.update(token.as_bytes());
    hex(&digest.finalize())
}

/// An upstream credential. Constructed inside the crate from the deployment's deposit, and shown to nobody.
///
/// The field is private and there is no public constructor, so a value of this type can only come from
/// [`Monitor::new`](crate::monitor::Monitor::new) having been handed one by the process that owns the tool.
/// A worker cannot build one, and the type it never sees is a capability it does not have.
///
/// The constructor is crate-private, so the worker's side of the boundary cannot mint one:
///
/// ```compile_fail
/// use specfence::monitor::Credential;
/// let forged = Credential::of("a-value-the-worker-invented");
/// ```
///
/// And it prints redacted in both formatters, which is where a debugging line would otherwise leak it:
///
/// ```no_run
/// # use specfence::monitor::Credential;
/// # let credential: Credential = unimplemented!();
/// assert_eq!(format!("{credential:?}"), "Credential(<redacted>)");
/// assert_eq!(format!("{credential}"), "<redacted>");
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    pub(crate) fn of(secret: &str) -> Credential {
        Credential(secret.to_string())
    }
}

/// Redacted, so a credential cannot reach a log through a `{:?}` somebody added while debugging.
impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential(<redacted>)")
    }
}

impl fmt::Display for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// The credentials a monitor holds, keyed on the tool they belong to.
///
/// Crate-private on purpose: the monitor is the only thing that names a credential, and the worker holds a
/// wire, not this.
#[derive(Debug, Default)]
pub(crate) struct KeyRing {
    held: HashMap<String, Credential>,
}

impl KeyRing {
    pub(crate) fn hold(&mut self, tool: &str, secret: &str) {
        self.held.insert(tool.to_string(), Credential::of(secret));
    }

    pub(crate) fn credential(&self, tool: &str) -> Option<&Credential> {
        self.held.get(tool)
    }
}

/// Where minted tokens come from.
///
/// A deployment passes its own source, because the only honest token source is one the platform supplies:
/// `getrandom`, or the kernel's CSPRNG through it. [`StdEntropy`] is the std-only stand-in this crate can
/// ship without a dependency, and it says what it is instead of implying the same guarantee.
pub trait Entropy: Send + Sync {
    /// Fill every byte. An implementation that cannot must not return a partly filled buffer.
    fn fill(&self, out: &mut [u8]);
}

/// A token source built from std alone.
///
/// Each block is the output of `RandomState`'s keyed SipHash-1-3 over a counter and the block before it.
/// `RandomState` seeds itself from the operating system once per process and never exposes the key, so the
/// bytes are unpredictable to another process and to anything that cannot read this one's memory.
///
/// What it is not: a CSPRNG with an API that can fail. If the platform's seed were degenerate this would
/// still produce bytes and would not know, where `getrandom` returns an error and the session is refused.
/// That difference is why [`Entropy`] is a trait: a real deployment injects the platform's source and this
/// type stays in tests.
#[derive(Debug, Default, Clone, Copy)]
pub struct StdEntropy;

static COUNTER: AtomicU64 = AtomicU64::new(0);

impl Entropy for StdEntropy {
    fn fill(&self, out: &mut [u8]) {
        let mut carried: u64 = 0;
        for (index, slot) in out.chunks_mut(8).enumerate() {
            let mut hasher = random_state().build_hasher();
            hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
            hasher.write_u64(carried);
            hasher.write_usize(index);
            carried = hasher.finish();
            let block = carried.to_le_bytes();
            slot.copy_from_slice(&block[..slot.len()]);
        }
    }
}

fn random_state() -> std::collections::hash_map::RandomState {
    std::collections::hash_map::RandomState::new()
}

/// A token minted from `entropy`.
pub(crate) fn mint(entropy: &dyn Entropy) -> String {
    let mut bytes = [0u8; TOKEN_BYTES];
    entropy.fill(&mut bytes);
    hex(&bytes)
}

/// The clock a session is measured against.
///
/// Injected rather than read, so a test can say "this approval is a millisecond past its TTL" without
/// sleeping for the TTL, and so a deployment can use whatever its runtime already trusts.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// Wall time since the monitor started.
#[derive(Debug, Clone, Copy)]
pub struct Monotonic {
    origin: Instant,
}

impl Monotonic {
    pub fn new() -> Monotonic {
        Monotonic {
            origin: Instant::now(),
        }
    }
}

impl Default for Monotonic {
    fn default() -> Monotonic {
        Monotonic::new()
    }
}

impl Clock for Monotonic {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}
