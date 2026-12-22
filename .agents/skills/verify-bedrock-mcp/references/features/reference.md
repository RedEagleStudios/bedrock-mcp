# Pack checks and authoring reference

## Sub-features

| Behavior | Tools |
| --- | --- |
| Inspect metadata and preview version changes | `pack_info`, `pack_fix_versions` |
| Validate files and resolve cross-file references | `pack_validate`, `pack_check` |
| Find schemas by content kind and version | `schema_list`, `schema_get` |
| Look up Script API symbols and components | `script_api`, `component_docs` |
| Check command syntax and evaluate expressions | `command_docs`, `molang_docs`, `molang_eval` |

## How to get to it (user POV)

- Open a scratch pack folder with a manifest and an item definition.
- Compare a valid reference with a missing texture in a copy.

## Driving it with bedrock-mcp

- Run `pack_info {"path":"Demo"}`, `pack_validate {"path":"Demo"}` and `pack_check {"path":"Demo"}`. Match the reported file to the changed reference.
- Preview `pack_fix_versions {"path":"Demo","fix":"min_engine_version","dry_run":true}` and check the working copy stays unchanged.
- Use `schema_list {"query":"item"}` then `schema_get` with a returned id. Compare `command_docs {"name":"give"}` with chat help.
- Run `molang_eval {"expression":"2 + 3"}` and check for 5.

## Gotchas

- First lookups can require network access and a writable cache.
- Static checks cannot establish in-game loading or rendering.
