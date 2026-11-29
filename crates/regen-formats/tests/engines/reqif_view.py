#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Reshape what the strictdoc `reqif` parser read of one ReqIF file into the requirements view as JSON.

Run by scripts/reference_engines.py inside the engine's own environment: python reqif_view.py INPUT.reqif
The parser and its object model are the engine's. This script is ReGen's and shares ReGen's reading of the view:
which attribute is the text and the title, how a type and an attribute are named (LONG-NAME), how XHTML becomes
text nodes. It states no residue: identifiers of definitions, timestamps and the header are not in the output.
"""
import json
import re
import sys

from lxml import etree
from reqif.parser import ReqIFParser

NUMBER = re.compile(r"-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?")
WRAP = '<r xmlns:xhtml="http://www.w3.org/1999/xhtml" xmlns:reqif-xhtml="http://www.w3.org/1999/xhtml" xmlns="http://www.w3.org/1999/xhtml">{}</r>'


def nodes(element):
    found = [element.text] if element.text else []
    for child in element:
        if isinstance(child.tag, str):
            node = {"e": etree.QName(child).localname}
            node.update({etree.QName(name).localname: value for name, value in child.attrib.items()})
            inner = nodes(child)
            if inner:
                node["c"] = inner
            found.append(node)
        if child.tail:
            found.append(child.tail)
    return found


def xhtml(value):
    return nodes(etree.fromstring(WRAP.format(value).encode("utf-8"), etree.XMLParser(resolve_entities=False, no_network=True)))


def plain(found):
    return "".join(node if isinstance(node, str) else plain(node.get("c", [])) for node in found)


LEXEMES = []


def number(lexeme):
    # A JSON number keeps its lexeme: it is written through a placeholder, since a serializer would respell it.
    if not NUMBER.fullmatch(lexeme):
        return lexeme
    LEXEMES.append(lexeme)
    return f"\x00number {len(LEXEMES) - 1}\x00"


def main():
    content = ReqIFParser.parse(sys.argv[1]).core_content.req_if_content
    types = {kind.identifier: kind for kind in content.spec_types or []}
    enumerations = {value.identifier: value.long_name for datatype in content.data_types or [] for value in getattr(datatype, "values", None) or []}
    view, items = {}, {}
    for found in content.spec_objects or []:
        kind = types[found.spec_object_type]
        names = {definition.identifier: definition for definition in kind.attribute_definitions or []}
        item, attributes = {"type": kind.long_name}, {}
        for attribute in found.attributes:
            definition = names[attribute.definition_ref]
            name, sort, value = definition.long_name, attribute.attribute_type.name, attribute.value
            if sort == "XHTML" and name == "ReqIF.Text":
                item["text"] = xhtml(value)
            elif sort == "XHTML" and name == "ReqIF.Name":
                item["title"] = plain(xhtml(value))
            elif sort == "XHTML":
                attributes[name] = xhtml(value)
            elif sort == "ENUMERATION":
                chosen = [enumerations[identifier] for identifier in value]
                attributes[name] = chosen if getattr(definition, "multi_valued", False) or len(chosen) != 1 else chosen[0]
            elif sort == "BOOLEAN":
                attributes[name] = value in ("true", "1")
            elif sort in ("INTEGER", "REAL"):
                attributes[name] = number(value)
            else:
                attributes[name] = value
        ordered = {key: item[key] for key in ("type", "title", "text") if key in item}
        if attributes:
            ordered["attributes"] = attributes
        items[found.identifier] = ordered
    if items:
        view["items"] = items
    links = {}
    for relation in content.spec_relations or []:
        links.setdefault(types[relation.relation_type_ref].long_name, {}).setdefault(relation.source, {})[relation.target] = {}
    if links:
        view["links"] = links

    def outline(children):
        return [{"item": node.spec_object, **({"outline": outline(node.children)} if node.children else {})} for node in children or []]
    documents = [{"id": found.identifier, **({"title": found.long_name} if found.long_name else {}), "outline": outline(found.children),
                  **({"type": types[found.specification_type].long_name} if found.specification_type in types else {})} for found in content.specifications or []]
    if documents:
        view["documents"] = documents
    text = json.dumps(view, ensure_ascii=False, separators=(",", ":"))
    sys.stdout.write(re.sub(r'"\\u0000number (\d+)\\u0000"', lambda found: LEXEMES[int(found.group(1))], text) + "\n")


if __name__ == "__main__":
    main()
