# SPDX-License-Identifier: Apache-2.0
"""Read the block-style YAML subset the release workflow uses, and refuse everything else.

Supported: block mappings with plain keys, block sequences, plain scalars, single-quoted scalars,
double-quoted scalars without escapes, literal block scalars with the plain `|` header, comments,
anchors on a mapping value or sequence item, and aliases to them. Refused: flow collections, quoted
or duplicate keys, every other block scalar header, tags, merge keys, escapes, multi-line plain
scalars, values YAML readers could take for numbers or booleans in another way, several documents
and tabs in indentation. A refusal names the line, so a workflow edit outside the subset fails the
structure test instead of being misread.
"""
import re

KEY = re.compile(r'([A-Za-z0-9_][A-Za-z0-9_.-]*):(?:[ ]+|$)')
ANCHOR = re.compile(r'&([A-Za-z0-9_-]+)(?:[ ]+|$)')
AMBIGUOUS = re.compile(r'[-+]?(\.?\d[\d._:]*([eE][-+]?\d+)?|0[xXoObB][\dA-Fa-f_]+|\.(inf|Inf|INF|nan|NaN|NAN))')


class YamlError(ValueError):
    pass


def _strip_comment(text):
    quote = None
    for index, char in enumerate(text):
        if quote:
            if char == quote:
                quote = None
        elif char in '\'"' and (index == 0 or text[index - 1] == ' '):
            quote = char
        elif char == '#' and (index == 0 or text[index - 1] == ' '):
            return text[:index].rstrip()
    return text.rstrip()


def _scalar(text, number):
    text = text.strip()
    if not text:
        return None
    if text[0] == "'":
        if len(text) < 2 or not text.endswith("'"):
            raise YamlError(f'line {number}: unterminated quoted scalar')
        inner = text[1:-1]
        if re.search(r"(?<!')'(?!')", inner.replace("''", '')):
            raise YamlError(f'line {number}: unsupported single-quoted scalar')
        return inner.replace("''", "'")
    if text[0] == '"':
        if len(text) < 2 or not text.endswith('"') or '\\' in text or '"' in text[1:-1]:
            raise YamlError(f'line {number}: unsupported double-quoted scalar')
        return text[1:-1]
    if text[0] in '[]{}!|>%@`,?:#&*-"\'' or text.startswith('<<'):
        raise YamlError(f'line {number}: unsupported scalar {text!r}')
    if ': ' in text or text.endswith(':') or ' #' in text:
        raise YamlError(f'line {number}: a plain scalar may not hold ": " or " #"')
    if text == 'true':
        return True
    if text == 'false':
        return False
    if text in ('null', '~'):
        return None
    if re.fullmatch(r'[1-9]\d{0,8}|0', text):
        return int(text)
    if AMBIGUOUS.fullmatch(text) or text.lower() in ('yes', 'no', 'on', 'off', 'y', 'n', 'true', 'false', 'null'):
        raise YamlError(f'line {number}: quote {text!r}; YAML readers differ on it')
    return text


class _Reader:
    def __init__(self, text):
        if re.search(r'^ *\t', text, re.M):
            raise YamlError('tabs in indentation are not supported')
        self.lines = text.split('\n')
        self.anchors = {}

    def significant(self, index):
        while index < len(self.lines):
            stripped = self.lines[index].strip()
            if stripped and not stripped.startswith('#'):
                if self.lines[index].startswith(('---', '...', '%')):
                    raise YamlError(f'line {index + 1}: directives and document markers are not supported')
                return index
            index += 1
        return index

    @staticmethod
    def indent(line):
        return len(line) - len(line.lstrip(' '))

    def is_item(self, index):
        stripped = self.lines[index].lstrip(' ')
        return stripped == '-' or stripped.startswith('- ')

    def block(self, index, indent):
        index = self.significant(index)
        if self.is_item(index):
            return self.sequence(index, indent)
        return self.mapping(index, indent, {})

    def nested(self, index, indent, number):
        """The block under a key or item whose own line ended after the indicator."""
        following = self.significant(index + 1)
        if following < len(self.lines):
            deeper = self.indent(self.lines[following])
            if deeper > indent or (deeper == indent and self.is_item(following)):
                return self.block(following, deeper)
        return None, index + 1

    def value(self, rest, index, indent, number):
        anchor = None
        found = ANCHOR.match(rest)
        if found:
            anchor, rest = found[1], rest[found.end():]
            if anchor in self.anchors:
                raise YamlError(f'line {number}: anchor &{anchor} is defined twice')
        if rest.startswith('*'):
            if anchor or not re.fullmatch(r'\*[A-Za-z0-9_-]+', rest) or rest[1:] not in self.anchors:
                raise YamlError(f'line {number}: unsupported alias {rest!r}')
            return self.anchors[rest[1:]], index + 1
        if rest.startswith(('|', '>')):
            if rest != '|':
                raise YamlError(f'line {number}: unsupported block scalar header {rest!r}; use a plain |')
            result, index = self.block_scalar(index + 1, indent, number)
        elif rest.startswith(('[', '{')):
            raise YamlError(f'line {number}: flow collections are not supported; use block style')
        elif rest:
            result, index = _scalar(rest, number), index + 1
            following = self.significant(index)
            if following < len(self.lines) and self.indent(self.lines[following]) > indent and \
                    not self.is_item(following):
                raise YamlError(f'line {following + 1}: multi-line plain scalars are not supported')
        else:
            result, index = self.nested(index, indent, number)
        if anchor:
            self.anchors[anchor] = result
        return result, index

    def block_scalar(self, index, indent, number):
        body = []
        while index < len(self.lines):
            line = self.lines[index]
            if line.strip() and self.indent(line) <= indent:
                break
            body.append(line)
            index += 1
        while body and not body[-1].strip():
            body.pop()
        content = [line for line in body if line.strip()]
        if not content:
            raise YamlError(f'line {number}: empty block scalar')
        width = self.indent(content[0])
        if any(self.indent(line) < width for line in content):
            raise YamlError(f'line {number}: a block scalar line is indented less than its first line')
        return '\n'.join(line[width:] if line.strip() else '' for line in body) + '\n', index

    def mapping(self, index, indent, result):
        while True:
            index = self.significant(index)
            if index >= len(self.lines) or self.indent(self.lines[index]) < indent:
                return result, index
            line = self.lines[index]
            if self.indent(line) > indent:
                raise YamlError(f'line {index + 1}: unexpected indentation')
            if self.is_item(index):
                return result, index
            content = _strip_comment(line[indent:])
            found = KEY.match(content)
            if not found:
                raise YamlError(f'line {index + 1}: expected "key: value" with a plain key')
            key = found[1]
            if key in result:
                raise YamlError(f'line {index + 1}: duplicate key {key!r}')
            result[key], index = self.value(content[found.end():].strip(), index, indent, index + 1)

    def sequence(self, index, indent):
        result = []
        while True:
            index = self.significant(index)
            if index >= len(self.lines) or self.indent(self.lines[index]) != indent or not self.is_item(index):
                if index < len(self.lines) and self.indent(self.lines[index]) > indent:
                    raise YamlError(f'line {index + 1}: unexpected indentation')
                return result, index
            content = _strip_comment(self.lines[index][indent + 1:])
            stripped = content.lstrip(' ')
            inner = indent + 1 + len(content) - len(stripped)
            if KEY.match(stripped):
                self.lines[index] = ' ' * inner + stripped
                item, index = self.mapping(index, inner, {})
            elif stripped[:1] in ('"', "'") and re.match(r'''("[^"]*"|'[^']*')\s*:''', stripped):
                raise YamlError(f'line {index + 1}: quoted keys are not supported')
            else:
                item, index = self.value(stripped, index, indent, index + 1)
            result.append(item)


def load(text):
    reader = _Reader(text)
    start = reader.significant(0)
    if start >= len(reader.lines):
        return None
    value, index = reader.block(start, reader.indent(reader.lines[start]))
    rest = reader.significant(index)
    if rest < len(reader.lines):
        raise YamlError(f'line {rest + 1}: content after the top-level collection')
    return value
