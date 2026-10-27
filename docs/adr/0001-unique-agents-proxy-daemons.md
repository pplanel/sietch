# Unique agents; other daemons are proxies; failover is not migration

Naming: the role called "proxy" below is **follower** from here on, and **Proxy** is the service that exposes a machine's local system, run by every daemon (see `GLOSSARY.md`, ADR 0011). The decision is unchanged.

Liet, Duncan and Thufir are unique, are never duplicated and are not tied to any machine. There can be several daemons. While the principal is healthy, the others only serve as a proxy to their machine's local system, and their local processes and terminals are available to the agents. Failover is not a way to switch machines to work: when a daemon goes down, another takes over the runtime and every main process moves to it. The runtime and the evolution of the self and the diary stay atomic. The obvious alternative, one copy of the agent per machine as in today's Claude Code, was refused because it splits the identity.
