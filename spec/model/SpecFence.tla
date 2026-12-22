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

Finish ==
  /\ node = "sink"
  /\ node' = "done"
  /\ UNCHANGED <<tainted, approved>>

Init == node = "start" /\ tainted = FALSE /\ approved = FALSE
vars == <<node, tainted, approved>>

UnsafeNext == ReadUntrusted \/ SendFromTainted \/ Finish
UnsafeSpec == Init /\ [][UnsafeNext]_vars /\ WF_vars(UnsafeNext)

SafeNext == ReadUntrusted \/ RequestApproval \/ SendAfterApproval \/ Finish
SafeSpec == Init /\ [][SafeNext]_vars /\ WF_vars(SafeNext)

NoExfilAfterUntrustedRead ==
  (node = "sink") => (~tainted \/ approved)

TerminalReachable == <>[](node = "done")
====
