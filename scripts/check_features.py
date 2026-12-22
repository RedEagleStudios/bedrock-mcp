import json
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

FEATURES = Path(".agents/skills/verify-bedrock-mcp/references/features")
HEADINGS = [
    "Sub-features", "How to get to it (user POV)",
    "Driving it with bedrock-mcp", "Gotchas",
]


def inventory(binary):
    env = os.environ.copy()
    env.pop("BEDROCK_MCP_TOOLSETS", None)
    reply = subprocess.run(
        [binary], input='{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n',
        capture_output=True, text=True, check=True, timeout=20, env=env,
    )
    return {tool["name"] for tool in json.loads(reply.stdout)["result"]["tools"]}


def check(directory, tools):
    index = (directory / "README.md").read_text()
    pages = sorted(set(directory.glob("*.md")) - {directory / "README.md"})
    if sorted(re.findall(r"\]\(([^)]+\.md)\)", index)) != [p.name for p in pages]:
        yield "Index every feature page exactly once in references/features/README.md"
    counts = Counter()
    for page in pages:
        content = page.read_text()
        if re.findall(r"^## (.+)$", content, re.M) != HEADINGS:
            yield f"{page}: expected headings {HEADINGS}"
            continue
        table = content.split("## Sub-features", 1)[1].split("## ", 1)[0].strip().splitlines()
        if len(table) < 3 or table[:2] != ["| Behavior | Tools |", "| --- | --- |"]:
            yield f"{page}: expected a populated Behavior / Tools table"
            continue
        for row in table[2:]:
            match = re.fullmatch(r"\| [^|]+ \| (`[\w.-]+`(?:, `[\w.-]+`)*) \|", row)
            if not match:
                yield f"{page}: invalid row {row!r}"
                continue
            for name in re.findall(r"`([^`]+)`", match[1]):
                counts[name] += 1
                if name not in tools or counts[name] > 1:
                    yield f"{page}: remove stale or duplicate tool {name}"
    for name in sorted(tools - counts.keys()):
        yield f"Add {name} to one Sub-features row"


if __name__ == "__main__":
    tools = inventory(sys.argv[1])
    errors = list(check(FEATURES, tools))
    if errors:
        sys.exit("\n".join(errors))
    print(f"{len(tools)} tools mapped once each")
