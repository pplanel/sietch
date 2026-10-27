# Single guardrails, managed by Pedro

The guardrails are a service and a module of the sietch, and they are single, like the agents. There is no per-machine version. Each daemon keeps a local replica, so it can decide without network. A local edit by Pedro is merged into that replica and applies only to the projects it refers to (a project rule). Every project rule goes through Pedro's approval. Enforcement lives in code, not in the prompt. The Harness² alternative, an optimizer that edits the guardrails, was refused: at most, the agent proposes.
