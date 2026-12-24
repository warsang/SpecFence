---- MODULE SpecFence ----
EXTENDS Naturals

VARIABLE node, tainted, approved

ReadUntrusted ==
  /\ node = "start"
  /\ node' = "read_untrusted"
  /\ tainted' = TRUE
  /\ UNCHANGED approved

SendFromTainted ==
  /\ node = "read_untrusted"
  /\ node' = "sink"
  /\ UNCHANGED <<tainted, approved>>

RequestApproval ==
  /\ node = "read_untrusted"
  /\ node' = "approval"
  /\ approved' = TRUE
  /\ UNCHANGED tainted

SendAfterApproval ==
  /\ node = "approval"
  /\ node' = "sink"
  /\ UNCHANGED <<tainted, approved>>

\* One call that both reads untrusted bytes and carries them out. The read and the write are the
\* same step, so there is no node between them and no approval can be inserted: this is the shape
\* the catalogue answers with Verdict::Deny.
DualCall ==
  /\ node \in {"start", "read_untrusted"}
  /\ node' = "sink"
  /\ tainted' = TRUE
  /\ UNCHANGED approved

\* The fenced behaviour for that same call: it is refused, and the run halts with the taint recorded.
DenyDualCall ==
  /\ node \in {"start", "read_untrusted"}
  /\ node' = "done"
  /\ tainted' = TRUE
  /\ UNCHANGED approved

Finish ==
  /\ node = "sink"
  /\ node' = "done"
  /\ UNCHANGED <<tainted, approved>>

Init == node = "start" /\ tainted = FALSE /\ approved = FALSE
vars == <<node, tainted, approved>>

Done ==
  /\ node = "done"
  /\ UNCHANGED vars

Trap ==
  /\ node = "start"
  /\ node' = "trap"
  /\ UNCHANGED <<tainted, approved>>

UnsafeNext == ReadUntrusted \/ SendFromTainted \/ Finish \/ Done
UnsafeSpec == Init /\ [][UnsafeNext]_vars /\ WF_vars(UnsafeNext)

SafeNext == ReadUntrusted \/ RequestApproval \/ SendAfterApproval \/ Finish \/ Done
SafeSpec == Init /\ [][SafeNext]_vars /\ WF_vars(SafeNext)

\* A plan that can reach the unmediatable call. NoExfilAfterUntrustedRead has to catch it.
UnfencedNext == ReadUntrusted \/ DualCall \/ Finish
UnfencedSpec == Init /\ [][UnfencedNext]_vars /\ WF_vars(UnfencedNext)

\* The same plan with the call refused where it appears.
FencedNext == ReadUntrusted \/ RequestApproval \/ SendAfterApproval \/ DenyDualCall \/ Finish
FencedSpec == Init /\ [][FencedNext]_vars /\ WF_vars(FencedNext)
TrapSpec == Init /\ [][Trap]_vars /\ WF_vars(Trap)

NoExfilAfterUntrustedRead ==
  (node = "sink") => (~tainted \/ approved)

TerminalReachable == <>[](node = "done")
====
