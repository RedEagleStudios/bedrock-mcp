---
name: verify-bedrock-mcp
description: Verify Bedrock MCP changes through the public stdio tools, select regression paths and collect evidence for agents and engineers.
---

# Verify Bedrock MCP

1. Read the [sweep index](references/features/README.md). Pick the affected rows and adjacent transitions.
2. Build the server and matching DLLs using the repository README. Run `./check` from the repository root. Restart the client after a DLL change.
3. Start the built server in a fresh stdio MCP session. Initialize, request `tools/list`, then send `tools/call` with the named tool and its arguments. Keep one session through cleanup. Each example pairs a name with its arguments. Replace example names and paths with local values.
4. Follow the proof bar. Report the revision, environment, entry points, observed effects, evidence locations and blocked variants. Keep run artifacts outside the checkout.
