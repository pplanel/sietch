# The lease service is a process of its own, arbitrated by NATS JetStream

Status: accepted (2026-10-27, PR #5).

Naming: the "lease service" below is called **LeaseD** from here on (see `GLOSSARY.md`), so that "service" keeps one meaning: a service of the daemon. The decision is unchanged.

Naming: the role called "proxy" below is **follower** from here on, and **Proxy** is the service that exposes a machine's local system, run by every daemon (see `GLOSSARY.md`, ADR 0011). The decision is unchanged.

The lease and the mandate are held by a **lease service**: one process per machine, separate from the daemon, that does not stop when the daemon dies and that watches it. It sees the daemon's process exit (SIGKILL, crash) and it sees the lease stop being renewed (a hang, or a daemon on another machine); either is enough to react. The lease service owns the rules (who holds the lease, the mandate, the refusal of an old mandate, who becomes principal next) and tells the daemon, as a view that can be watched, which role it has.

The runtime state (open sessions, approval queue, scheduled events) is the snapshot the new principal reloads. Each module persists its part through a state store trait that knows versions, conditional writes and watching, and nothing about what a mandate means. Every one of those writes is fenced by the mandate.

The daemons on the three Macs and the VPS share one arbiter: a NATS JetStream cluster (Raft). No single node decides, and a promoted replica cannot lose the last lease. The same cluster carries events between agents and from outside, through an `EventSource` adapter with a durable consumer, delivered at least once and consumed only by the principal.

Rules that come with it:

- A principal that cannot renew its lease stops (steps down).
- A daemon that does not renew within the TTL loses the lease and the mandate with it; taking the lease again gives the next mandate.
- The cluster has 3 voting nodes (the VPS and two Macs); the fourth place is a client or a leaf node. Four voters tolerate no more failures than three.
- The local process watch is a fast signal: the lease service releases the lease early only when it knows the process is dead. Between machines, the lease is the truth.
- The daemon asks its own lease service, over a local socket, for its role and mandate; only the lease service acquires, renews and releases the lease. It renews only while the daemon's heartbeat arrives, so a hung daemon cannot keep it.
- Fencing must be atomic: a write applies only if the lease it was made under is still current. A compare-and-set on one key is not enough across keys. The first ticket proves it with two competing writers (candidate: one stream with expected-last-sequence); if NATS cannot give it, this ADR is reopened.
- Restarting a dead daemon is launchd's job, not the lease service's.
- gRPC is unaffected: it is how the principal commands a proxy's local system for a session.

## Considered Options

- The lease as a library inside the daemon (what ADR 0008 allowed): refused, because the one that must refuse a stuck principal cannot be that principal, and it dies with it.
- Redis: refused. Replication is asynchronous, so a promoted replica can lack the last lease or mandate and two principals appear; a single instance is a single point of failure.
- etcd: fits the lease, the transaction and the watch, but does not carry events; it would be a second system next to a bus.
- Watching only the PID: refused, because it sees neither a hang nor a daemon on another machine.
