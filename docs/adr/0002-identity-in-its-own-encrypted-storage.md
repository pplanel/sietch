# Identity lives in its own storage, encrypted with the agent's key

Identity (self and diary) stops being local `self.md` and `moments.md` files tied to the Mac. It moves to its own storage layer, separate from the session history and encrypted with the agent's key. The key comes from a `SecretStorage` (1Password, KMS…) and is never bound to a Mac's hardware. This lets an agent run on any machine without copying the identity. Access to the identity is through MCP or a tool, asynchronous and, where possible, outside the session's context.

## Considered Options

- A single layer for history and identity: refused, because the two have different confidentiality and lifecycles.
- The Mac Keychain: refused, because it ties the identity to the hardware.
