# The tool list sent to the model is fixed

In the Anthropic API the cache prefix follows the order tools → system → messages, and changing any tool definition invalidates everything after it. So the list sent to the model is fixed: the base tools plus two meta-tools from an MCP, one that searches the catalog and one that calls the chosen capability. The catalog (tools, skills and subagents, filtered by the session's profile) changes at runtime without touching the prefix. This avoids loading different tools per profile, which would mean one prefix, and one cache, per profile.
