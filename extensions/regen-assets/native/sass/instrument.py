# SPDX-License-Identifier: Apache-2.0
"""Build-time lexical source transformation of exactly bound Dart parser files.
This never reads/parses asset data. Dart Sass remains the only Sass parser.
"""
import json
import re


def tokens(text):
    result = []
    i = 0
    def quoted(start, raw=False):
        quote = text[start]
        delimiter = quote * (3 if text.startswith(quote * 3, start) else 1)
        at = start + len(delimiter)
        while at < len(text):
            if text.startswith(delimiter, at):
                return at + len(delimiter)
            if not raw and text[at] == '\\':
                at += 2
            elif not raw and text.startswith('${', at):
                at = interpolation(at + 2)
            else:
                at += 1
        raise ValueError('unterminated selected Dart string')
    def interpolation(at):
        depth = 1
        while at < len(text):
            if text[at] in "\"'":
                at = quoted(at)
            elif text.startswith('//', at):
                end = text.find('\n', at)
                at = len(text) if end < 0 else end
            elif text[at] == '{':
                depth += 1; at += 1
            elif text[at] == '}':
                depth -= 1; at += 1
                if depth == 0:
                    return at
            else:
                at += 1
        raise ValueError('unterminated selected Dart interpolation')
    while i < len(text):
        start = i
        if text[i].isspace():
            i += 1; continue
        if text.startswith('//', i):
            end = text.find('\n', i); i = len(text) if end < 0 else end; continue
        if text.startswith('/*', i):
            depth = 1; i += 2
            while depth and i < len(text):
                if text.startswith('/*', i): depth += 1; i += 2
                elif text.startswith('*/', i): depth -= 1; i += 2
                else: i += 1
            if depth: raise ValueError('unterminated selected Dart comment')
            continue
        if text[i] in "\"'" or (text[i] == 'r' and i + 1 < len(text) and text[i + 1] in "\"'"):
            raw = text[i] == 'r'; i = quoted(i + 1 if raw else i, raw)
        elif text[i].isalnum() or text[i] in '_$':
            i += 1
            while i < len(text) and (text[i].isalnum() or text[i] in '_$'): i += 1
        elif text.startswith('=>', i): i += 2
        else: i += 1
        result.append((text[start:i], start, i))
    return result


def instrument(text, relative):
    ts = tokens(text)
    by_start = {start: n for n, (_, start, _) in enumerate(ts)}
    pairs = {}
    stack = []
    for n, (token, _, _) in enumerate(ts):
        if token in ('(', '[', '{'): stack.append((token, n))
        elif token in (')', ']', '}'):
            if not stack or stack[-1][0] != {')': '(', ']': '[', '}': '{'}[token]:
                raise ValueError('unbalanced selected Dart source')
            _, opening = stack.pop(); pairs[opening] = n
    if stack: raise ValueError('unbalanced selected Dart source')
    # Exact upstream declaration indentation is independently digest-bound.
    # This matches record/generic returns as well as ordinary method returns;
    # parameter and body boundaries come from balanced lexical tokens, not a
    # regex pretending to parse the asset language.
    declaration = re.compile(r'^  (?![ \t]|static\b)([^\n;=]+?[ \t]+)([A-Za-z_$][\w$]*)(?:<[^\n;=]+>)?\(', re.M)
    patches = []
    hooks = []
    for match in declaration.finditer(text):
        if match.group(1).lstrip().startswith(('return ', 'throw ', 'new ', 'final ', 'var ')):
            continue
        opening = by_start.get(match.end() - 1)
        if opening is None: continue  # comment/string, never a declaration
        closing = pairs[opening]
        body = closing + 1
        if body >= len(ts): raise ValueError('missing selected method body')
        kind, start, end = ts[body]
        if kind == ';': continue  # abstract method
        if kind not in ('{', '=>'):
            raise ValueError(f'unsupported selected method seam: {relative}/{match.group(2)} before {kind!r}')
        name = relative + '/' + match.group(2)
        hooks.append(name)
        label = json.dumps(name)
        if kind == '{':
            finish = pairs[body]
            patches.append((end, end, '\nfinal regenStart = scanner.position;\nregenRecord(' + label + ", 'enter', scanner, regenStart);\ntry {\n"))
            patches.append((ts[finish][1], ts[finish][1], "\n} catch (_) { regenRecord(" + label + ", 'throw', scanner, regenStart); rethrow; } finally { regenRecord(" + label + ", 'leave', scanner, regenStart); }\n"))
        else:
            finish = body + 1
            while finish < len(ts) and ts[finish][0] != ';':
                if finish in pairs: finish = pairs[finish]
                finish += 1
            if finish == len(ts): raise ValueError('missing selected arrow semicolon')
            expression = text[end:ts[finish][1]]
            patches.append((start, ts[finish][2], '{ return regenProduction(scanner, ' + label + ', () => ' + expression + '); }'))
    if not hooks: raise ValueError('required parser production seams absent: ' + relative)
    for start, end, replacement in sorted(patches, reverse=True):
        text = text[:start] + replacement + text[end:]
    return "import 'regen_observe.dart';\n" + text, hooks
