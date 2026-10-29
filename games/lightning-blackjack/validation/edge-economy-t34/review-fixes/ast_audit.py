"""Rust AST spans and authored decisions; excludes straight-line ? propagation."""
from tree_sitter import Language, Parser
import tree_sitter_rust
import json
from pathlib import Path
import re
import subprocess

language = Language(tree_sitter_rust.language())
parser = Parser(language)
functions, wide = [], []
for path in subprocess.check_output(['git', 'diff', '4d77636a4a11c79d29246600f0c1aed6c8c073fc', '--name-only'], text=True).splitlines():
    if not path.endswith('.rs'):
        continue
    data = Path(path).read_bytes()
    tree = parser.parse(data)
    changed, line = set(), 0
    diff = subprocess.check_output(['git', 'diff', '4d77636a4a11c79d29246600f0c1aed6c8c073fc', '--unified=0', '--', path], text=True)
    for row in diff.splitlines():
        if row.startswith('@@'):
            line = int(re.search(r'\+(\d+)', row).group(1))
        elif row.startswith(('+++', '---')):
            continue
        elif row.startswith('+'):
            changed.add(line)
            line += 1
        elif not row.startswith('-'):
            line += 1
    for n, text in enumerate(data.decode().splitlines(), 1):
        if n in changed and len(text) > 100:
            wide.append({'path': path, 'line': n, 'length': len(text)})
    nodes = [tree.root_node]
    while nodes:
        node = nodes.pop()
        nodes.extend(node.named_children)
        if node.type != 'function_item':
            continue
        start, end = node.start_point.row + 1, node.end_point.row + 1
        if not changed.intersection(range(start, end + 1)):
            continue
        counts, body = {}, [node]
        while body:
            child = body.pop()
            body.extend(child.named_children)
            if child.type in ['if_expression', 'for_expression', 'while_expression', 'loop_expression']:
                counts[child.type] = counts.get(child.type, 0) + 1
            if child.type == 'match_expression':
                arms = sum(a.type == 'match_arm' for block in child.named_children
                           if block.type == 'match_block' for a in block.named_children)
                counts['match alternatives'] = counts.get('match alternatives', 0) + max(0, arms - 1)
            if child.type == 'let_declaration' and child.child_by_field_name('alternative') is not None:
                counts['let-else'] = counts.get('let-else', 0) + 1
            if child.type == 'match_arm' and ' if ' in data[child.start_byte:child.end_byte].decode().split('=>')[0]:
                counts['guards'] = counts.get('guards', 0) + 1
            if child.type == 'binary_expression':
                for op in child.children:
                    if op.type in ['&&', '||']:
                        counts[op.type] = counts.get(op.type, 0) + 1
        name = node.child_by_field_name('name')
        functions.append({'path': path, 'name': data[name.start_byte:name.end_byte].decode(),
                          'line': start, 'end': end, 'physical_lines': end - start + 1,
                          'complexity': 1 + sum(counts.values()), 'counts': counts})
result = {'definition': __doc__, 'functions': functions, 'new_wide_lines': wide,
          'over_limit': [f for f in functions if f['physical_lines'] > 100 or f['complexity'] > 8]}
Path(__file__).with_name('standards-ast-audit.json').write_text(json.dumps(result, indent=2)+'\n')
print(json.dumps({k: v for k, v in result.items() if k != 'functions'}, indent=2))
