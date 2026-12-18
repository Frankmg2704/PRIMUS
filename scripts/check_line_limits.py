"""Fail CI when a tracked source file exceeds the project 500-line limit."""
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE_SUFFIXES = {
    ".rs", ".py", ".cs", ".ps1", ".c", ".cc", ".cpp", ".h", ".hpp",
    ".kt", ".java", ".js", ".jsx", ".ts", ".tsx", ".go", ".swift",
}
EXCLUDED_PARTS = {".git", "target", "node_modules", "dist", "build", "vendor"}


def main() -> int:
    violations = []
    for path in ROOT.rglob("*"):
        if not path.is_file() or path.suffix.lower() not in SOURCE_SUFFIXES:
            continue
        if EXCLUDED_PARTS.intersection(path.parts):
            continue
        count = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
        if count > 500:
            violations.append((path.relative_to(ROOT), count))
    if violations:
        for path, count in violations:
            print(f"FAIL: {path} has {count} lines (maximum 500)")
        return 1
    print("PASS: all source files are at or below 500 lines")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
