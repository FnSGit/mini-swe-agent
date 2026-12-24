#!/usr/bin/env python3
"""Translate the English documentation under ``docs/`` into ``docs/zh/``.

The translation is a structural mirror: one ``docs/zh/<page>.md`` per
``docs/<page>.md``. Code fences, inline code, link targets, mkdocs directives,
admonition types and HTML tags are verified against the source after every
translation; mismatches are reported back to the model and retried once.

Incremental by default: a page is translated only when it has no translation
yet or its source changed since the last run (tracked by a sha256 manifest,
``docs/zh/.translate-manifest.json``, so checkouts and mtimes don't matter).

Usage:
    python scripts/translate_docs.py                  # translate new/changed pages
    python scripts/translate_docs.py --force          # retranslate everything
    python scripts/translate_docs.py usage/mini.md    # restrict to path suffixes
    python scripts/translate_docs.py --check          # verify mirror, no network

The model endpoint defaults to a local OpenAI-compatible proxy; override it
with ``TRANSLATE_BASE_URL`` / ``TRANSLATE_MODEL``.
"""

from __future__ import annotations

import argparse
import concurrent.futures as cf
import hashlib
import json
import os
import posixpath
import re
import sys
import time
from pathlib import Path

import requests

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "docs"
OUT = DOCS / "zh"
MANIFEST = OUT / ".translate-manifest.json"

BASE_URL = os.environ.get("TRANSLATE_BASE_URL", "http://127.0.0.1:24080/v1")
MODEL = os.environ.get("TRANSLATE_MODEL", "qwen4-35b")
TIMEOUT = 300
MAX_TOKENS = 30000

SYSTEM = """你是资深技术文档译者。把用户给出的英文 Markdown 文档完整翻译成简体中文。

硬性规则：
1. 代码块（``` 或 ~~~ 围栏内，包含围栏语言标记后的全部内容）必须逐字符原样保留，包括其中的英文注释、提示符、输出，一个字符都不要改。
2. 行内代码 `...` 原样保留，不翻译其中内容。
3. 所有链接地址、图片地址、HTML 属性值（href、src、class、id、style、data-*）、锚点 #... 原样保留；只翻译链接/图片的可读文字。
4. Markdown 结构原样保留：标题层级与数量一致、列表标记、表格结构与列数、引用块。
5. admonition 指令原样保留：`!!! note "..."` / `??? tip "..."` 中的类型词（note/tip/warning/info/abstract/question/example/details/danger/caution/important/quote）保持英文，只翻译引号内的标题；缩进保持不变。
6. `{% include-markdown ... %}`、`--8<-- "..."`、`::: module.Class` 这类 mkdocs 指令逐字符原样保留，整行不翻译、不改路径。
7. 保留全部 HTML 标签、属性、class 名、`<span class="material-icons ...">icon_name</span>` 里的 icon_name；只翻译标签之间的可见文字。
8. 专有名词保留英文：mini-swe-agent、SWE-bench、SWE-agent、LiteLLM、litellm、OpenRouter、Portkey、Docker、podman、Singularity、Apptainer、Bubblewrap、Contree、YAML、JSON、Python、CLI、API、API key、token、prompt、agent、environment、model、trajectory、config、LLM、LM、GitHub、Slack、PyPI、uv、pip、ProgramBench 等；类名、函数名、配置键名、环境变量、命令行参数保持原样。
9. 中文表达自然、术语前后一致、简洁准确；不要添加原文没有的内容，不要省略原文内容。
10. 只输出译文本身。不要用 ``` 包裹整个输出，不要任何前言、后记或说明。"""

_FENCE_OPEN = re.compile(r"^([ \t]*)(`{3,}|~{3,})(.*)$")
_HEADING = re.compile(r"^(#{1,6}) (.+)$")
_ATTR_ID = re.compile(r"\{#([A-Za-z0-9_-]+)\}")


def _fence_open(line: str) -> re.Match[str] | None:
    m = _FENCE_OPEN.match(line)
    if m and m.group(2).startswith("`") and "`" in m.group(3):
        return None  # CommonMark: ``` info with a backtick is not a fence
    return m


def _fence_end(lines: list[str], i: int, indent: str, delim: str) -> int:
    close = re.compile(rf"^{re.escape(indent)}{re.escape(delim[0])}{{{len(delim)},}}[ \t]*$")
    j = i + 1
    while j < len(lines) and not close.match(lines[j]):
        j += 1
    return min(j + 1, len(lines))


def fence_blocks(text: str) -> list[str]:
    lines, out, i = text.split("\n"), [], 0
    while i < len(lines):
        m = _fence_open(lines[i])
        if m:
            end = _fence_end(lines, i, m.group(1), m.group(2))
            out.append("\n".join(lines[i:end]))
            i = end
        else:
            i += 1
    return out


def strip_fences(text: str) -> str:
    lines, kept, i = text.split("\n"), [], 0
    while i < len(lines):
        m = _fence_open(lines[i])
        if m:
            i = _fence_end(lines, i, m.group(1), m.group(2))
        else:
            kept.append(lines[i])
            i += 1
    return "\n".join(kept)


def _directive_kinds(body: str) -> list[str]:
    kinds = []
    for line in body.split("\n"):
        s = line.strip()
        if s.startswith("{% include-markdown"):
            kinds.append("include-markdown")
        elif s.startswith("--8<--"):
            kinds.append("snippet")
        elif s.startswith(":::"):
            kinds.append(s.split()[0])
    return sorted(kinds)


def structural(text: str) -> dict[str, list[str]]:
    body = strip_fences(text)
    return {
        "headings": re.findall(r"(?m)^(#{1,6}) ", body),
        "links": sorted(re.findall(r"\]\(([^)]*)\)", body)),
        "inline_code": sorted(re.findall(r"`([^`\n]+)`", body)),
        "admonitions": sorted(re.findall(r"(?m)^\s*(!!!|\?\?\?)\s+(\w+)", body)),
        "directives": _directive_kinds(body),
        "html_tags": sorted(re.findall(r"</?([a-zA-Z][a-zA-Z0-9]*)", body)),
        "html_classes": sorted(re.findall(r'class="([^"]*)"', body)),
    }


def check(src: str, dst: str) -> list[str]:
    problems: list[str] = []
    if fence_blocks(src) != fence_blocks(dst):
        problems.append("fence blocks differ")
    a, b = structural(src), structural(dst)
    for key, want in a.items():
        got = b[key]
        if want == got:
            continue
        if key in ("links", "inline_code"):
            missing = [x for x in want if x not in got]
            extra = [x for x in got if x not in want]
            problems.append(f"{key} differ: missing={missing[:5]} extra={extra[:5]}")
        else:
            problems.append(f"{key} differ: {want[:8]} != {got[:8]}")
    return problems


def source_pages() -> list[Path]:
    return sorted(p.relative_to(DOCS) for p in DOCS.rglob("*.md") if p.relative_to(DOCS).parts[0] != "zh")


def page_anchors() -> dict[Path, set[str]]:
    """Fragments that links point at, keyed by the English page they target.

    A translated heading gets a different slug, so any fragment another page
    (or the page itself) links to has to be pinned explicitly on the target.
    """
    anchors: dict[Path, set[str]] = {}
    for rel in source_pages():
        body = strip_fences((DOCS / rel).read_text())
        for url in re.findall(r"\]\(([^)]+)\)", body):
            if url.startswith(("http://", "https://", "mailto:", "/")):
                continue
            path, _, fragment = url.partition("#")
            if not fragment:
                continue
            if not path:
                target = rel
            else:
                resolved = (DOCS / rel).parent / path
                if not resolved.is_file() or DOCS not in resolved.resolve().parents:
                    continue
                target = Path(posixpath.normpath(resolved.relative_to(DOCS).as_posix()))
            anchors.setdefault(target, set()).add(fragment)
    return anchors


def _resolve_include(rel: Path, quoted: str) -> Path | None:
    """Resolve an include path the way the mkdocs plugins do (page dir, docs dir, repo root)."""
    page_dir = (DOCS / rel).parent
    for base in (page_dir, DOCS, ROOT):
        candidate = (base / quoted).resolve()
        if candidate.is_file():
            return candidate
    return None


def _rewrite_directive_paths(rel: Path, dst: str) -> str:
    """Point include directives at the translated counterpart when one exists."""

    def mirror_target(quoted: str) -> str | None:
        if "://" in quoted:
            return None
        candidate = _resolve_include(rel, quoted)
        if candidate is None or DOCS not in candidate.parents:
            return None
        mirror = OUT / candidate.relative_to(DOCS)
        if not mirror.is_file():
            return None
        # `include-markdown` resolves bare paths against docs_dir, snippets against repo root
        target = mirror.relative_to(DOCS).as_posix()
        return f"docs/{target}" if quoted.startswith("docs/") else target

    def replace_include(m: re.Match[str]) -> str:
        target = mirror_target(m.group(2))
        return m.group(0) if target is None else f"{m.group(1)}{target}{m.group(3)}"

    def replace_snippet(m: re.Match[str]) -> str:
        target = mirror_target(m.group(2))
        return m.group(0) if target is None else f'{m.group(1)}"{target}{m.group(3)}'

    dst = re.sub(r'(\{%\s*include-markdown\s+)"([^"]+)"(\s*%\})', replace_include, dst)
    return re.sub(r'(--8<--\s+)"([^"]+)(")', replace_snippet, dst)


def _rewrite_relative_assets(rel: Path, dst: str) -> str:
    """Keep relative links to non-markdown files (e.g. assets/) resolvable from docs/zh/."""
    page_dir, mirror_dir = (DOCS / rel).parent, (OUT / rel).parent

    def replace(m: re.Match[str]) -> str:
        prefix, url, suffix = m.group(1), m.group(2), m.group(3)
        if url.startswith(("/", "#", "http://", "https://", "mailto:")) or not url:
            return m.group(0)
        path = url.split("#")[0].split("?")[0]
        if (mirror_dir / path).exists():
            return m.group(0)
        target = (page_dir / path).resolve()
        if not target.is_file():
            return m.group(0)
        new = posixpath.relpath(target.relative_to(ROOT).as_posix(), mirror_dir.relative_to(ROOT).as_posix())
        return f"{prefix}{new}{url[len(path) :]}{suffix}"

    return re.sub(r'(\]\(|\bsrc="|\bhref=")([^)\s"]+)(\)|")', replace, dst)


def postprocess(rel: Path, src: str, dst: str, anchors: set[str] | None = None) -> str:
    """Pin English heading slugs that links rely on, then fix mirror-relative paths."""
    from markdown.extensions.toc import slugify

    src_headings = [_HEADING.match(line) for line in strip_fences(src).split("\n")]
    src_slugs = []
    for m in src_headings:
        if not m:
            continue
        explicit = _ATTR_ID.search(m.group(2))
        src_slugs.append(explicit.group(1) if explicit else slugify(m.group(2).strip(), "-"))

    lines, out, i, hi = dst.split("\n"), [], 0, 0
    while i < len(lines):
        fm = _fence_open(lines[i])
        if fm:
            end = _fence_end(lines, i, fm.group(1), fm.group(2))
            out.extend(lines[i:end])
            i = end
            continue
        line = lines[i]
        if _HEADING.match(line) and hi < len(src_slugs):
            slug = src_slugs[hi]
            hi += 1
            # collapse duplicated `{#x} {#x}` the model sometimes emits
            line = re.sub(r"(\{#[A-Za-z0-9_-]+\})\s+\1", r"\1", line)
            if slug in (anchors or ()) and not _ATTR_ID.search(line):
                line = f"{line} {{#{slug}}}"
        out.append(line)
        i += 1

    dst = _rewrite_relative_assets(rel, "\n".join(out))
    return _rewrite_directive_paths(rel, dst)


def _post(payload: dict) -> dict:
    url = f"{BASE_URL.rstrip('/')}/chat/completions"
    for attempt in range(3):
        try:
            r = requests.post(url, json=payload, timeout=TIMEOUT)
            r.raise_for_status()
            return r.json()
        except Exception as e:  # noqa: BLE001
            if attempt == 2:
                raise
            print(f"retry after {type(e).__name__}: {e}", flush=True)
            time.sleep(5)
    raise RuntimeError("unreachable")


def translate(rel: Path) -> tuple[Path, str, list[str]]:
    anchors = page_anchors().get(rel, set())
    src = (DOCS / rel).read_text()
    messages = [
        {"role": "system", "content": SYSTEM},
        {"role": "user", "content": f"请翻译下面这篇文档：\n\n{src}"},
    ]
    payload = {"model": MODEL, "messages": messages, "max_tokens": MAX_TOKENS, "temperature": 0.2}
    dst = _post(payload)["choices"][0]["message"]["content"].strip()
    # strip an accidental outer fence around the whole document
    if src.startswith("#") and dst.startswith("```") and dst.endswith("```"):
        dst = dst[dst.find("\n") + 1 :].rsplit("\n```", 1)[0].rstrip() + "\n"
    if not dst.endswith("\n"):
        dst += "\n"
    dst = postprocess(rel, src, dst, anchors)
    problems = check(src, dst)
    if problems:
        fix = (
            "你上一次的译文违反了以下规则，请重新输出完整译文（只输出译文）：\n- "
            + "\n- ".join(problems)
            + "\n特别注意：代码块、行内代码、链接地址、admonition 类型词、mkdocs 指令、HTML 标签必须与原文逐字符一致。"
        )
        messages = messages[:2] + [{"role": "assistant", "content": dst}, {"role": "user", "content": fix}]
        payload = {"model": MODEL, "messages": messages, "max_tokens": MAX_TOKENS, "temperature": 0.1}
        dst = _post(payload)["choices"][0]["message"]["content"].strip()
        if not dst.endswith("\n"):
            dst += "\n"
        dst = postprocess(rel, src, dst, anchors)
        problems = check(src, dst)
    return rel, dst, problems


def _hash(rel: Path) -> str:
    return hashlib.sha256((DOCS / rel).read_bytes()).hexdigest()


def load_manifest() -> dict[str, str]:
    """Source hash recorded when each translation was last produced."""
    if not MANIFEST.exists():
        return {}
    return json.loads(MANIFEST.read_text())


def save_manifest(manifest: dict[str, str]) -> None:
    MANIFEST.parent.mkdir(parents=True, exist_ok=True)
    MANIFEST.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")


def _is_stale(rel: Path, manifest: dict[str, str]) -> bool:
    return not (OUT / rel).exists() or manifest.get(rel.as_posix()) != _hash(rel)


def _anchors_on(page: Path) -> set[str]:
    """Fragments a translated page actually exposes: explicit ids, <a name>, heading slugs."""
    from markdown.extensions.toc import slugify

    text = page.read_text()
    found = set(re.findall(r"\{#([A-Za-z0-9_-]+)\}", text)) | set(re.findall(r'name="([^"]+)"', text))
    for line in strip_fences(text).split("\n"):
        m = _HEADING.match(line)
        if m and not _ATTR_ID.search(m.group(2)):
            found.add(slugify(m.group(2).strip(), "-"))
    return found


def _link_problems(rel: Path) -> list[str]:
    """Relative links that do not resolve, plus fragments that no longer exist on the target page."""
    page = OUT / rel
    problems = []
    for url in re.findall(r"\]\(([^)]+)\)", strip_fences(page.read_text())):
        if url.startswith(("http://", "https://", "mailto:", "/")):
            continue
        path, _, fragment = url.partition("#")
        target = page if not path else page.parent / path
        if not target.is_file():
            problems.append(f"broken link: {rel}: {url}")
            continue
        if fragment and target.suffix == ".md" and fragment not in _anchors_on(target):
            problems.append(f"missing fragment: {rel}: {url}")
    return problems


def run_check() -> int:
    problems: list[str] = []
    stale: list[str] = []
    manifest = load_manifest()
    pages = source_pages()
    for rel in pages:
        mirror = OUT / rel
        if not mirror.exists():
            problems.append(f"missing: {rel}")
            continue
        if _is_stale(rel, manifest):
            stale.append(str(rel))
        for issue in check((DOCS / rel).read_text(), mirror.read_text()):
            problems.append(f"structure: {rel}: {issue}")
        problems.extend(_link_problems(rel))
    for mirror in sorted(p.relative_to(OUT) for p in OUT.rglob("*.md")):
        if not (DOCS / mirror).exists():
            problems.append(f"orphan: {mirror}")
    for p in problems:
        print(p)
    for rel in stale:
        print(f"stale (source changed since translation): {rel}")
    print(f"checked {len(pages)} pages; {len(problems)} problem(s); {len(stale)} stale")
    return 1 if problems else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("only", nargs="*", help="translate only pages whose path ends with one of these")
    parser.add_argument("--force", action="store_true", help="retranslate even if the translation is current")
    parser.add_argument("--check", action="store_true", help="verify the mirror without calling the model")
    parser.add_argument("--jobs", type=int, default=2, help="concurrent requests (default: 2)")
    args = parser.parse_args()

    if args.check:
        return run_check()

    manifest = load_manifest()
    files = source_pages()
    if args.only:
        files = [f for f in files if any(f.as_posix().endswith(o) for o in args.only)]
    if not args.force:
        files = [f for f in files if _is_stale(f, manifest)]
    print(f"{len(files)} page(s) to translate -> {OUT.relative_to(ROOT)}", flush=True)

    failures: dict[str, list[str]] = {}
    t0 = time.time()
    with cf.ThreadPoolExecutor(max_workers=max(1, args.jobs)) as ex:
        futures = {ex.submit(translate, rel): rel for rel in files}
        for fut in cf.as_completed(futures):
            rel = futures[fut]
            try:
                rel, dst, problems = fut.result()
            except Exception as e:  # noqa: BLE001
                failures[str(rel)] = [f"ERROR {e}"]
                print(f"ERR  {rel}: {e}", flush=True)
                continue
            out = OUT / rel
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_text(dst)
            manifest[rel.as_posix()] = _hash(rel)
            save_manifest(manifest)
            if problems:
                failures[str(rel)] = problems
                print(f"WARN {rel}: {problems}", flush=True)
            else:
                print(f"ok   {rel}", flush=True)

    print(f"done in {time.time() - t0:.1f}s; failures={len(failures)}", flush=True)
    for rel, problems in sorted(failures.items()):
        print(f"  {rel}: {problems}", flush=True)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
