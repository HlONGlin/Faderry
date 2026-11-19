#!/usr/bin/env python3
"""Render the Faderry Chinese Markdown user manual as a standalone HTML book."""

from html import escape
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "docs" / "Faderry_用户使用教程.md"
TARGET = ROOT / "docs" / "Faderry_用户使用教程.html"


def inline(text: str) -> str:
    text = escape(text)
    text = re.sub(r"`([^`]+)`", r"<code>\1</code>", text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', text)
    return text


def render_markdown(source: str) -> str:
    lines = source.splitlines()
    output: list[str] = []
    paragraph: list[str] = []
    list_kind: str | None = None
    table: list[str] = []
    code: list[str] = []
    in_code = False
    chapter_number = 0
    chapter_open = False

    def flush_paragraph() -> None:
        if paragraph:
            output.append(f"<p>{inline(' '.join(paragraph))}</p>")
            paragraph.clear()

    def close_list() -> None:
        nonlocal list_kind
        if list_kind:
            output.append(f"</{list_kind}>")
            list_kind = None

    def flush_table() -> None:
        if not table:
            return
        rows = [line.strip().strip("|").split("|") for line in table]
        header = rows[0]
        body = [row for row in rows[1:] if not all(re.fullmatch(r"\s*:?-+:?\s*", cell) for cell in row)]
        output.append("<div class=\"table-wrap\"><table><thead><tr>" + "".join(f"<th>{inline(cell.strip())}</th>" for cell in header) + "</tr></thead><tbody>")
        for row in body:
            output.append("<tr>" + "".join(f"<td>{inline(cell.strip())}</td>" for cell in row) + "</tr>")
        output.append("</tbody></table></div>")
        table.clear()

    for line in lines:
        if line.startswith("```"):
            flush_paragraph()
            close_list()
            flush_table()
            if in_code:
                output.append(f"<pre><code>{escape(chr(10).join(code))}</code></pre>")
                code.clear()
            in_code = not in_code
            continue
        if in_code:
            code.append(line)
            continue

        if line.startswith("|"):
            flush_paragraph()
            close_list()
            table.append(line)
            continue
        flush_table()

        heading = re.match(r"^(#{1,3})\s+(.+)$", line)
        if heading:
            flush_paragraph()
            close_list()
            level = len(heading.group(1))
            title = heading.group(2).strip()
            if level == 2:
                if chapter_open:
                    output.append("</section>")
                chapter_number += 1
                output.append(f'<section class="chapter" id="chapter-{chapter_number}">')
                chapter_open = True
            output.append(f"<h{level}>{inline(title)}</h{level}>")
            continue

        bullet = re.match(r"^\s*-\s+(.+)$", line)
        ordered = re.match(r"^\s*\d+\.\s+(.+)$", line)
        if bullet or ordered:
            flush_paragraph()
            kind = "ul" if bullet else "ol"
            if list_kind != kind:
                close_list()
                output.append(f"<{kind}>")
                list_kind = kind
            output.append(f"<li>{inline((bullet or ordered).group(1))}</li>")
            continue

        if not line.strip():
            flush_paragraph()
        else:
            close_list()
            paragraph.append(line.strip())

    flush_paragraph()
    close_list()
    flush_table()
    if in_code:
        raise ValueError("Unclosed Markdown code fence")
    if chapter_open:
        output.append("</section>")
    return "\n".join(output)


def main() -> None:
    markdown = SOURCE.read_text(encoding="utf-8")
    body = render_markdown(markdown)
    chapters = re.findall(r'<section class="chapter" id="chapter-(\d+)">\s*<h2>(.*?)</h2>', body, re.S)
    nav = "\n".join(f'<a href="#chapter-{number}">{title}</a>' for number, title in chapters)
    document = f"""<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="description" content="Faderry 当前版本的中文用户教程与操作参考">
<title>Faderry 用户使用教程</title>
<style>
:root {{ color-scheme: light; --ink:#202a30; --muted:#59676f; --line:#d6dee1; --paper:#fff; --accent:#087f78; --soft:#edf6f4; }}
* {{ box-sizing:border-box; }}
html {{ scroll-behavior:smooth; }}
body {{ margin:0; background:#eef2f3; color:var(--ink); font:16px/1.75 "Segoe UI","Microsoft YaHei",sans-serif; }}
.book {{ max-width:1240px; margin:0 auto; display:grid; grid-template-columns:260px minmax(0,1fr); background:var(--paper); min-height:100vh; }}
nav {{ position:sticky; top:0; height:100vh; overflow:auto; padding:28px 20px; border-right:1px solid var(--line); background:#f8faf9; }}
nav h2 {{ margin:0 0 16px; font-size:18px; }}
nav a {{ display:block; padding:5px 8px; color:#34444b; text-decoration:none; font-size:13px; border-radius:4px; }}
nav a:hover {{ background:var(--soft); color:var(--accent); }}
.search {{ width:100%; margin:0 0 14px; padding:9px 10px; border:1px solid var(--line); border-radius:4px; font:inherit; font-size:13px; }}
#search-status {{ font-size:12px; color:var(--muted); }}
[hidden] {{ display:none !important; }}
main {{ min-width:0; padding:42px clamp(22px,6vw,78px) 80px; }}
h1 {{ margin:0 0 8px; font-size:34px; line-height:1.25; }}
h2 {{ margin:42px 0 18px; padding-top:14px; border-top:1px solid var(--line); font-size:24px; line-height:1.35; }}
.chapter:first-of-type h2 {{ margin-top:32px; }}
h3 {{ margin:28px 0 10px; font-size:18px; }}
p {{ margin:12px 0; }}
li {{ margin:5px 0; }}
ul,ol {{ padding-left:1.5em; }}
strong {{ color:#172a30; }}
code {{ padding:2px 5px; border-radius:3px; background:#edf1f2; font:0.9em Consolas,"Cascadia Code",monospace; overflow-wrap:anywhere; }}
pre {{ overflow:auto; padding:16px; border-radius:5px; background:#1c282d; color:#eef5f3; line-height:1.55; }}
pre code {{ padding:0; background:none; color:inherit; }}
.table-wrap {{ overflow-x:auto; margin:16px 0; }}
table {{ width:100%; border-collapse:collapse; font-size:14px; }}
th,td {{ padding:9px 11px; border:1px solid var(--line); text-align:left; vertical-align:top; }}
th {{ background:#f0f6f5; }}
blockquote {{ margin:16px 0; padding:10px 16px; border-left:3px solid var(--accent); background:var(--soft); }}
@media(max-width:800px) {{ .book {{ display:block; }} nav {{ position:relative; height:auto; max-height:42vh; border-right:0; border-bottom:1px solid var(--line); }} main {{ padding:28px 20px 60px; }} h1 {{ font-size:28px; }} }}
@media print {{ body {{ background:#fff; font-size:11pt; }} .book {{ display:block; max-width:none; }} nav,.search {{ display:none; }} .chapter[hidden] {{ display:block !important; }} main {{ padding:0; }} h1 {{ font-size:26pt; }} h2 {{ break-after:avoid; font-size:18pt; }} h3 {{ break-after:avoid; }} p,li {{ orphans:3; widows:3; }} pre,.table-wrap {{ break-inside:avoid; }} a {{ color:inherit; text-decoration:none; }} }}
</style>
</head>
<body>
<div class="book">
<nav aria-label="章节目录"><h2>Faderry 使用教程</h2><label for="search">按关键词查章节</label><input id="search" class="search" type="search" placeholder="例如：迷你模式、保存"><p id="search-status" aria-live="polite"></p><div id="chapter-nav">{nav}</div></nav>
<main id="content">{body}</main>
</div>
<script>
const search = document.getElementById('search');
search.addEventListener('input', () => {{
  const term = search.value.trim().toLocaleLowerCase();
  let count = 0;
  document.querySelectorAll('main section.chapter').forEach(section => {{
    section.hidden = Boolean(term) && !section.textContent.toLocaleLowerCase().includes(term);
    if (!section.hidden) count++;
    const link = document.querySelector('nav a[href="#' + section.id + '"]');
    if (link) link.hidden = section.hidden;
  }});
  document.getElementById('search-status').textContent = term ? '找到 ' + count + ' 个相关章节；清空搜索查看全书。' : '';
}});
</script>
</body>
</html>
"""
    TARGET.write_text(document, encoding="utf-8", newline="\n")
    print(f"Rendered {TARGET.relative_to(ROOT)} ({len(chapters)} chapters)")


if __name__ == "__main__":
    main()
