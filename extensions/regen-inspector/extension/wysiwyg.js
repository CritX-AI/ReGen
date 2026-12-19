// SPDX-License-Identifier: Apache-2.0
(function(root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.RegenWysiwyg = factory();
})(globalThis, () => {
  "use strict";
  const rich = /^(?:p|li|td|th|h[1-6]|a|img|strong|em|del)$/;
  const unsupported = "Unsupported markup. Remove the formatting or edit in VSCodium.";
  const directives = /<!--|\]\[|^[ \t]*\[[^\]\r\n]+\]:/m;
  const marker = /^([ \t]*(?:[-*+]|\d+[.)])[ \t]+)/;
  const fence = /^([ \t]*)(`{3,}|~{3,})/;
  const clean = text => text.replaceAll("\u00a0", " ").replace(/\r\n?/g, "\n");
  function check(condition, message = unsupported) {
    if (!condition) throw Error(message);
  }

  function elementHierarchy(element, rootDoc, full = false) {
    const chain = [];
    for (let node = element; node && node !== rootDoc; node = node.parentElement) {
      check(chain.length < 65, "Select a shallower element.");
      const id = node.id && /^[a-zA-Z0-9_-]{1,32}$/.test(node.id) ? "#" + node.id : "";
      chain.unshift({element:node, label:node.localName + id});
      if (["body","article","main"].includes(node.localName)) break;
    }
    if (full || chain.length <= 5) return chain;
    const compact = [];
    for (const step of chain) {
      if (step.label !== "div" || step.element === element || step === chain[0]) compact.push(step);
      else if (compact.at(-1)?.element) compact.push({element:null, label:"…"});
    }
    return compact;
  }

  function safeLink(url) {
    return typeof url === "string" && url.length <= 8192 && !/[\u0000-\u001f<>\\]/.test(url) &&
      (!/^[a-z][a-z0-9+.-]*:/i.test(url.trim()) || /^(https?|mailto|tel):/i.test(url.trim()));
  }

  function markdownContext(element) {
    const tag = element.localName;
    const cell = tag === "td" || tag === "th" || Boolean(element.closest?.("td,th"));
    const heading = /^h[1-6]$/.test(tag) || Boolean(element.closest?.("h1,h2,h3,h4,h5,h6"));
    return {cell, singleLine:cell || heading};
  }

  function inlineCode(text, cell) {
    check(text.length, "Enter code or remove the code formatting.");
    // Table rows split before code spans are parsed. Only an odd number
    // of preceding backslashes protects the pipe.
    if (cell) text = text.replace(/(?<!\\)(?:\\\\)*\|/g, "\\$&");
    const runs = new Set(Array.from(text.matchAll(/`+/g), match => match[0].length));
    let n = 1;
    while (runs.has(n)) n++;
    const ticks = "`".repeat(n);
    const space = /^`|`$|^ +$|^ .* $/.test(text) ? " " : "";
    return ticks + space + text.replaceAll("\n", " ") + space + ticks;
  }

  function wrap(text, delimiter) {
    const inner = text.trim();
    if (!inner) return text;
    return text.slice(0, text.length - text.trimStart().length) + delimiter + inner + delimiter +
      text.slice(text.trimEnd().length);
  }

  function fenced(source, text, eol) {
    const lines = source.split(/\r?\n/);
    const opening = lines.shift(), closing = lines.pop();
    const match = opening.match(fence);
    check(match && closing, "Open this code block in VSCodium.");
    const boundary = new RegExp("^[ \\t]*" + match[2][0] + "{" + match[2].length + ",}[ \\t]*$");
    check(boundary.test(closing), "Open this code block in VSCodium.");
    const edited = text.replace(/\n$/, "").split("\n");
    check(edited.length * match[1].length <= 131072, "The indented block exceeds 128 KiB.");
    check(!edited.some(line => boundary.test(line)), "A code line closes the fence. Edit the fence in VSCodium.");
    return [opening, ...edited.map(line => match[1] + line), closing].join(eol);
  }

  // Keep the entire suffix, including escapes, balanced parentheses and
  // the title, without interpreting a generated URL.
  function suffixEnd(source, start) {
    let depth = 1, quote = "";
    for (let i = start + 1; i < source.length; i++) {
      const c = source[i];
      if (c === "\\") i++;
      else if (quote) {
        if (c === quote) quote = "";
      } else if (c === "<") quote = ">";
      else if (depth === 1 && /\s/.test(source[i-1]) && /['"(]/.test(c)) quote = c === "(" ? ")" : c;
      else if (c === "(") check(++depth <= 64);
      else if (c === ")" && --depth === 0) return i + 1;
    }
    throw Error(unsupported);
  }

  // Preserve UTF-16 offsets so link labels and destinations still slice the
  // original Markdown. Both readers cap the selection at 64 KiB before scanning.
  function stripCodeFromMarkdown(source) {
    if (!source.includes("`") && !source.includes("~~~")) return source;
    const masked = source.split("");
    function hide(start, end) {
      for (let i = start; i < end; i++) {
        if (source[i] !== "\n" && source[i] !== "\r") masked[i] = " ";
      }
    }
    function spans(start, end) {
      const text = source.slice(start, end);
      // Only search forward for a closer known to exist. Unmatched runs
      // stay literal and cannot cause repeated scans of the same suffix.
      const last = new Map();
      for (const run of text.matchAll(/`+/g)) last.set(run[0].length, run.index);
      const outside = /\\[\s\S]|`+/g, inside = /`+/g;
      let open;
      while ((open = outside.exec(text))) {
        const width = open[0].length;
        if (open[0][0] === "\\" || !(last.get(width) > open.index)) continue;
        inside.lastIndex = outside.lastIndex;
        while (inside.exec(text)[0].length !== width) { /* unequal runs are code */ }
        hide(start + open.index, start + inside.lastIndex);
        outside.lastIndex = inside.lastIndex;
      }
    }
    let start = 0, opening = null;
    for (const line of source.matchAll(/^[ \t]*(`{3,}|~{3,})([^\r\n]*)/gm)) {
      const [, run, info] = line;
      if (!opening) {
        if (run[0] === "`" && info.includes("`")) continue;
        spans(start, line.index);
        start = line.index;
        opening = run;
      } else if (run[0] === opening[0] && run.length >= opening.length && /^[ \t]*$/.test(info)) {
        const end = line.index + line[0].length;
        hide(start, end);
        start = end;
        opening = null;
      }
    }
    if (!opening) spans(start, source.length);
    return masked.join("");
  }

  function hasDirectives(source) {
    return directives.test(stripCodeFromMarkdown(source));
  }

  function markdownLinks(source, masked) {
    const links = [], brackets = [];
    const auto = /<([a-z][a-z0-9+.-]{1,31}:[^\s<>]*|[^\s<>@]+@[^\s<>@]+)>/iy;
    const glossary = /\[\[([^\[\]|\r\n]+)(?:\|([^\[\]|\r\n]+))?\]\]/y;
    for (let i = 0; i < masked.length;) {
      const c = masked[i++];
      if (c === "\\") { i++; continue; }
      if (c === "<") {
        auto.lastIndex = i - 1;
        const match = auto.exec(masked);
        if (!match) continue;
        const raw = match[1];
        links.push({tag:"a", autolinkRaw:raw, plainLabel:raw.trim(),
          autolinkUrl:/^[a-z][a-z0-9+.-]*:/i.test(raw) ? raw : "mailto:" + raw});
        i = auto.lastIndex;
      } else if (c === "[" || (c === "!" && source[i] === "[")) {
        if (c === "[" && masked[i] === "[" && masked[i-2] !== "[" && masked[i-2] !== "!") {
          glossary.lastIndex = i - 1;
          const match = glossary.exec(masked);
          if (match && masked.slice(i - 1, glossary.lastIndex) === source.slice(i - 1, glossary.lastIndex)) {
            links.push({tag:"a", term:match[1], explicitPipe:match[2] !== undefined,
              plainLabel:(match[2] ?? match[1]).trim()});
            i = glossary.lastIndex;
            continue;
          }
        }
        check(brackets.length < 64);
        if (c === "!") i++;
        // Reserve the outer position before scanning a linked image.
        const entry = {tag:c === "!" ? "img" : "a", autolinkRaw:null, labelStart:i};
        brackets.push(entry);
        links.push(entry);
      } else if (c === "]" && brackets.length) {
        const entry = brackets.pop();
        if (source[i] !== "(") continue;
        const end = suffixEnd(source, i);
        entry.plainLabel = source.slice(entry.labelStart, i - 1).replace(/`+/g, "").trim();
        entry.rawSuffix = source.slice(i, end);
        i = end;
      }
    }
    return links.filter(entry => entry.rawSuffix || entry.autolinkRaw || entry.term);
  }

  function prepareEditBindings(element, descriptor) {
    const originalLinks = new WeakMap();
    if (descriptor.role !== "markdown") return originalLinks;
    const source = descriptor.sourceSlice;
    check(typeof source === "string" && source.length <= 65536);
    const masked = stripCodeFromMarkdown(source);
    check(!directives.test(masked));
    // Plain code has no rendered links. fenced() validates block delimiters.
    const tag = element.localName;
    if (tag === "pre" || tag === "code") return originalLinks;
    const links = markdownLinks(source, masked);
    const nodes = tag === "a" || tag === "img" ? [element] : element.querySelectorAll("a, img");
    // A surplus occurrence makes it ambiguous which label owns the Markdown destination.
    const domCounts = new Map(), authoredCounts = new Map();
    function count(counts, label) {
      counts.set(label, (counts.get(label) || 0) + 1);
    }
    for (const node of nodes) {
      if (node.localName === "a") count(domCounts, node.textContent.trim());
    }
    for (const entry of links) {
      if (entry.tag === "a") count(authoredCounts, entry.plainLabel);
    }
    let li = 0;
    for (const node of nodes) {
      const href = node.getAttribute(node.localName === "img" ? "src" : "href");
      const idText = node.textContent.trim();
      const fragment = "#ID-" + idText;
      const isAutoId = node.localName === "a" && !node.classList.contains("regen-term-ref") &&
        idText && !node.hasAttribute("title") &&
        node.childNodes.length === 1 && (node.firstChild.nodeType === 3 ||
          (node.firstChild.localName === "code" && node.firstChild.childNodes.length <= 1)) &&
        typeof href === "string" && (href === fragment || href.endsWith(".html" + fragment));
      if (isAutoId) {
        const authored = authoredCounts.get(idText) || 0;
        check(!(authored > 0 && domCounts.get(idText) > authored));
        const next = links[li];
        if (next?.tag !== "a" || next.term !== undefined || next.plainLabel !== idText) {
          originalLinks.set(node, {autoIdLink:true, renderedUrl:href});
          continue;
        }
      }
      const entry = links[li++];
      check(entry && node.localName === entry.tag);
      if (entry.term !== undefined) check(node.getAttribute("data-term") === entry.term);
      originalLinks.set(node, {...entry, renderedUrl:href});
    }
    check(li === links.length);
    return originalLinks;
  }

  function serializeEditedElement(element, descriptor, bindings) {
    const {role, sourceSlice:slice, sourceFormat} = descriptor;
    const tag = element.localName;
    check(descriptor.editable !== false && typeof slice === "string" && slice.length <= 65536);
    let remaining = 131072, nodes = 0;
    function consume(value) {
      remaining -= value.length;
      check(remaining >= 0 && !/[\0\uD800-\uDFFF]/u.test(value), "Check the text and the 128 KiB edit limit.");
      return clean(value);
    }
    function plain(node) {
      for (const child of node.childNodes) {
        check(++nodes <= 100000);
        if (child.nodeType === 3 || child.localName === "br") continue;
        // ReGen highlights tokens inside fenced code without changing their text.
        check(node.localName === "code" && child.localName === "span" &&
          /^tk-[a-z-]+$/.test(child.getAttribute("class")) && !child.children.length);
      }
      return consume(node.textContent);
    }
    if (role !== "markdown") {
      check(["json","jsonl","yaml","toml"].includes(sourceFormat) && descriptor.valueKind === "string");
      const text = plain(element);
      check(!["yaml","toml"].includes(sourceFormat) || !text.includes("\n"), "Use a single line for this value.");
      return JSON.stringify(text);
    }
    check(!hasDirectives(slice), "Open directives and reference links in VSCodium.");
    const eol = slice.includes("\r\n") ? "\r\n" : "\n";
    let end = slice.length;
    while (slice[end - 1] === "\n") end -= slice[end - 2] === "\r" ? 2 : 1;
    const trailing = slice.slice(end);
    const source = slice.slice(0, end);
    if (tag === "pre" || (tag === "code" && element.parentElement?.localName === "pre")) {
      const code = element.childNodes.length === 1 && element.firstChild?.localName === "code" ? element.firstChild : element;
      return fenced(source, plain(code), eol) + trailing;
    }
    const {cell, singleLine} = markdownContext(element);
    if (tag === "code") return inlineCode(plain(element), cell) + trailing;
    check(rich.test(tag));
    const list = tag === "li" && source.match(marker)?.[1];
    const prefix = source.match(/\n([ \t>]+)/)?.[1] || (list ? " ".repeat(list.length) : "");
    function continuation() {
      remaining -= prefix.length;
      check(remaining >= 0, "The indented text exceeds 128 KiB.");
      return eol + prefix;
    }
    const hardBreak = singleLine ? () => " " : () => "  " + continuation();
    function escape(text) {
      const escaped = text.replace(/[\\*_`\[<\]~]/g, "\\$&")
        .replace(/&(?=#?\w+;)/g, "&amp;");
      return cell ? escaped.replace(/\|/g, "\\|") : escaped;
    }
    function inline(node, depth) {
      check(depth <= 64 && ++nodes <= 100000);
      if (node.nodeType === 3) return escape(consume(node.data)).replace(/\n/g, singleLine ? " " : continuation);
      check(node.nodeType === 1);
      const name = node.localName;
      check(!node.hasAttribute?.("style") || node === element, unsupported);
      if (name === "br") return hardBreak();
      if (name === "code") return inlineCode(plain(node), cell);
      const direct = node === element;
      const body = Array.from(node.childNodes, child => inline(child, depth + 1)).join("");
      if (direct && !["strong","em","del","a","img"].includes(tag)) return body;
      switch (name) {
        case "span":
          check(!direct && !node.hasAttribute("data-regen-missing"));
          return body;
        case "b": case "strong": return wrap(body, direct && source.startsWith("__") ? "__" : "**");
        case "i": case "em": return wrap(body, direct && source.startsWith("_") ? "_" : "*");
        case "s": case "del": return wrap(body, "~~");
        case "a": case "img": {
          const image = name === "img";
          let url = node.getAttribute(image ? "src" : "href");
          if (direct && url === null && descriptor.removeLink) return body;
          check(safeLink(url), "Check the link address.");
          consume(url);
          const label = image ? "![" + escape(consume(node.getAttribute("alt") || "")) + "]" : "[" + body + "]";
          const entry = bindings?.get(node);
          if (entry && entry.renderedUrl === url) {
            if (entry.autoIdLink) return body;
            if (entry.term !== undefined) {
              const invalid = /[[\]|\r\n]/;
              check(Array.from(node.childNodes).every(child => child.nodeType === 3 && !invalid.test(child.data)) &&
                !invalid.test(body) && body.trim(), "Edit glossary link syntax in VSCodium.");
              return !entry.explicitPipe && body === entry.term ? "[[" + entry.term + "]]" :
                "[[" + entry.term + "|" + body + "]]";
            }
            if (entry.autolinkRaw === null) return label + entry.rawSuffix;
            if (node.textContent === entry.autolinkRaw) return "<" + entry.autolinkRaw + ">";
            url = entry.autolinkUrl;
            check(safeLink(url), "Check the link address.");
          }
          const title = direct ? null : node.getAttribute("title");
          const destination = url.replace(cell ? /[ ()|]/g : /[ ()]/g, c => "%" + c.charCodeAt(0).toString(16));
          return label + "(" + destination + (title ? " " + JSON.stringify(consume(title)) : "") + ")";
        }
        default: throw Error(unsupported);
      }
    }

    let body = inline(element, 0);
    if (/^h[1-6]$/.test(tag)) {
      body = body.replace(/\r?\n/g, " ");
      const atx = source.match(/^[ \t]*#{1,6}(?:[ \t]+|$)/);
      if (atx) body = atx[0] + body + (source.match(/[ \t]+#+[ \t]*$/)?.[0] || "");
      else {
        const underline = source.match(/\r?\n[ \t]*(?:=+|-+)[ \t]*$/);
        check(underline);
        body += underline[0];
      }
    } else if (tag === "li") {
      check(list, "Select the paragraph inside this list item.");
      body = list + body;
    } else if (tag === "td" || tag === "th") {
      if (!body.trim()) return " " + trailing;
      body = (source.match(/^[ \t]+/)?.[0] || " ") + body + (source.match(/[ \t]+$/)?.[0] || " ");
    }
    check(body.trim(), "Enter text or remove this element in VSCodium.");
    return body + trailing;
  }

  function canEditDescriptor(descriptor, element) {
    if (!descriptor?.editable || !element || element.isContentEditable) return false;
    try {
      if (descriptor.role !== "markdown" && JSON.parse(descriptor.sourceSlice) !== element.textContent) return false;
      serializeEditedElement(element, descriptor, prepareEditBindings(element, descriptor));
      return true;
    } catch { return false; }
  }

  return {hasDirectives, elementHierarchy, markdownContext, canEditDescriptor, prepareEditBindings, serializeEditedElement, safeLink};
});
