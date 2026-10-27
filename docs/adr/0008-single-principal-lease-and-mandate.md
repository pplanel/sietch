# One principal at a time, with lease and mandate

Amended by ADR 0009: the lease and the mandate are held by a service of its own, arbitrated by a NATS JetStream cluster, and not by a storage layer. The rest stands.

Naming: the role called "proxy" below is **follower** from here on, and **Proxy** is the service that exposes a machine's local system, run by every daemon (see `GLOSSARY.md`, ADR 0011). The decision is unchanged.

The whole runtime (free agents, sessions, loop, tools, guardrails, events, queue) runs on a single principal daemon. The other daemons stay as proxies of the local system and in hot standby. Runtime state lives in a third storage layer, separate from identity and history. The principal renews a lease in it and signs every write with its mandate. If the lease expires, a proxy takes it with the next mandate, and the storage starts refusing writes from the old mandate. This guarantees that an agent never writes from two places, even when a principal hangs without going down.

## Considered Options

- Running sessions on the proxy of the project's machine: refused in favor of a single place of execution.
- Lease only, without mandate: refused, because it does not protect against a hung principal that keeps writing.
