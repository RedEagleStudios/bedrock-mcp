import re
import subprocess
import sys
from functools import cache
from pathlib import Path

from tree_sitter import Query, QueryCursor
from tree_sitter_language_pack import get_parser

LANGUAGES = {
    ".rs": "rust", ".ts": "typescript", ".tsx": "tsx", ".js": "javascript",
    ".sh": "bash", ".ps1": "powershell", ".py": "python", ".toml": "toml",
    ".yml": "yaml", ".yaml": "yaml", ".Dockerfile": "dockerfile",
}


@cache
def grammar(language):
    parser = get_parser(language)
    kinds = ["line_comment", "block_comment"] if language == "rust" else ["comment"]
    query = Query(parser.language, " ".join(f"({kind}) @comment" for kind in kinds))
    return parser, query


def comments(language, data):
    parser, query = grammar(language)
    root = parser.parse(data).root_node
    nodes = QueryCursor(query).captures(root).get("comment", [])
    return sorted(nodes, key=lambda node: node.start_byte)


def allowed(language, node):
    value = node.text.decode().strip()
    if node.start_byte == 0 and value.startswith("#!") and language in {"python", "bash"}:
        return True
    if language == "rust" and re.fullmatch(r"// SAFETY: \S.*", value):
        target = node.next_named_sibling
        if target and target.type == "field_identifier":
            target = target.parent.parent
        return target and re.search(rb"\bunsafe\b", target.text)
    if language == "rust" and value.startswith("/** # Safety\n"):
        target = node.next_named_sibling
        while target and target.type == "attribute_item":
            target = target.next_named_sibling
        return target and target.type == "function_item" and b"unsafe" in target.text.split(b"fn ")[0]
    return bool(re.fullmatch(r"(?:#|//|/\*)\s*https?://[\w.-]+\.[a-zA-Z]+(?:/\S*)?\s*(?:\*/)?", value))


def sources():
    files = subprocess.check_output(["git", "ls-files", "-co", "--exclude-standard", "-z"])
    for name in files.decode().split("\0"):
        path = Path(name)
        language = "bash" if name == "check" else LANGUAGES.get(path.suffix)
        if language and path.is_file():
            yield path, language, path.read_bytes()


DEADLINE_CALLS = {
    "wait_trusted_connection": ("trust_prompt", "deadline"),
    "trust_prompt": ("screen_lines", "Some(deadline)"),
    "screen_lines": ("capture_within", "deadline"),
    "capture_within": ("still::grab", "left(&*self.clock)"),
}


def regressions(path, data):
    parser, _ = grammar("rust")
    root = parser.parse(data).root_node
    query = Query(parser.language, "(call_expression) @call")
    for call in QueryCursor(query).captures(root).get("call", []):
        function = call.child_by_field_name("function")
        arguments = call.child_by_field_name("arguments")
        if function is None or arguments is None:
            continue
        name = function.text.decode().split(".")[-1]
        args = [b"".join(arg.text.split()).decode() for arg in arguments.named_children]
        if name == "Command::new" and args == ['"parec"']:
            statement = call
            while statement.parent and statement.parent.type in {"field_expression", "call_expression"}:
                statement = statement.parent
            if b'"--monitor-stream=' not in statement.text:
                yield call, "select the game stream with --monitor-stream or report audio unavailable"
        if path.parent.name != "session":
            continue
        owner = call.parent
        while owner and owner.type != "function_item":
            owner = owner.parent
        if owner is None:
            continue
        caller = owner.child_by_field_name("name").text.decode()
        if caller not in DEADLINE_CALLS:
            continue
        callee, budget = DEADLINE_CALLS[caller]
        if (name == callee and args[-1:] != [budget]) or (caller == "screen_lines" and name == "capture"):
            yield call, f"forward the original trust deadline to {callee} with {budget}"
        if caller == "wait_trusted_connection" and name in {"sleep", "wait_connected"}:
            if args != ["Duration::ZERO"] and not any("left(self)" in arg for arg in args):
                yield call, "cap the wait by the time left on the WebSocket deadline"


def main():
    count = violations = 0
    for path, language, data in sources():
        if language == "rust" and path.parts[:3] == ("crates", "mcp", "src"):
            for call, message in regressions(path, data):
                violations += 1
                print(f"{path}:{call.start_point.row + 1}: {message}")
        for node in comments(language, data):
            count += 1
            if not allowed(language, node):
                violations += 1
                print(f"{path}:{node.start_point.row + 1}: move the fact into a name, type or test, or delete the comment")
    print(f"{count} comments, {violations} violations")
    return int(bool(violations))


if __name__ == "__main__":
    sys.exit(main())
