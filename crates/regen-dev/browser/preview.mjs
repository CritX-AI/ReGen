// SPDX-License-Identifier: Apache-2.0
import { assert, artifact, bytesView, strictMetadata } from '../../regen-state/browser/bundle.mjs';
const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
export class InertPreview {
  /** Display already produced SVG bytes, never a control-DOM SVG or a blob URL.
   * The model/ResourceStage owns digest custody. This independent XML admission
   * rejects instead of repairing; the opaque-origin frame is a second boundary.
   */
  static staticSvg({ artifact: ref, bytes }, { maximumBytes = 1048576, title = 'Static model-produced drawing' } = {}) {
    artifact(ref); bytesView(bytes, maximumBytes);
    assert(ref.media_type === 'image/svg+xml' && ref.bytes === bytes.length, 'exact SVG artifact required');
    const source = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    assert(!source.includes('\0') && !/<[!?]/.test(source), 'SVG declarations, entities and processing instructions forbidden');
    const xml = new DOMParser().parseFromString(source, 'image/svg+xml'), svg = xml.documentElement;
    assert(!xml.querySelector('parsererror') && svg?.localName === 'svg'
      && svg.namespaceURI === 'http://www.w3.org/2000/svg', 'standalone XML SVG required');
    const tags = new Set(['svg', 'defs', 'linearGradient', 'stop', 'mask', 'rect', 'path', 'g', 'title']);
    const attributes = new Set(['xmlns', 'viewBox', 'width', 'height', 'id', 'class', 'role', 'aria-label',
      'data-view', 'data-segment', 'data-role', 'data-revision', 'data-state-sha256', 'data-model-sha256',
      'data-specimen-sha256', 'data-recipe-sha256', 'gradientUnits', 'x1', 'x2', 'y1', 'y2',
      'offset', 'stop-color', 'stop-opacity', 'maskUnits', 'maskContentUnits', 'x', 'y',
      'd', 'fill', 'stroke', 'stroke-width', 'stroke-linecap', 'opacity', 'mask', 'transform',
      'pathLength', 'stroke-dasharray', 'stroke-dashoffset']);
    const ids = new Set(), references = [];
    const nodes = [...xml.getElementsByTagName('*')];
    assert(nodes.length <= 10000 && svg.hasAttribute('viewBox'), 'bounded SVG viewBox required');
    for (const node of nodes) {
      assert(node.namespaceURI === svg.namespaceURI && tags.has(node.localName)
        && (node === svg || node.localName !== 'svg'), 'forbidden SVG element or namespace');
      for (const a of node.attributes) {
        assert(attributes.has(a.name) && (!a.namespaceURI || (a.name === 'xmlns' && node === svg))
          && !/[\u0000-\u001f]/u.test(a.value), 'forbidden SVG attribute');
        if (a.name === 'id') {
          assert(/^[a-z][a-z0-9-]{0,191}$/.test(a.value) && !ids.has(a.value), 'unique safe SVG ID required');
          ids.add(a.value);
        }
        if (['mask', 'stroke', 'fill'].includes(a.name)) {
          if (a.value.startsWith('url(')) {
            const local = /^url\(#([a-z][a-z0-9-]{0,191})\)$/.exec(a.value);
            assert(local, 'only exact local SVG references allowed'); references.push(local[1]);
          } else assert(a.name !== 'mask' && /^(?:none|#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?)$/.test(a.value), 'literal SVG paint required');
        }
        if (a.name === 'stop-color') assert(/^#[0-9a-fA-F]{3}(?:[0-9a-fA-F]{3})?$/.test(a.value), 'literal SVG gradient color required');
      }
      for (const child of node.childNodes) {
        assert(child.nodeType === Node.ELEMENT_NODE || (child.nodeType === Node.TEXT_NODE
          && (node.localName === 'title' || !child.textContent.trim())), 'forbidden SVG node');
      }
    }
    assert(references.every(id => ids.has(id)), 'unresolved SVG local reference');
    const frame = document.createElement('iframe'); frame.setAttribute('sandbox', '');
    frame.title = title; frame.referrerPolicy = 'no-referrer'; frame.setAttribute('loading', 'eager');
    const csp = "default-src 'none'; script-src 'none'; style-src 'none'; img-src 'none'; font-src 'none'; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
    frame.srcdoc = `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="referrer" content="no-referrer"><title>Static drawing</title></head><body>${source}</body></html>`;
    return frame;
  }
  /** Scriptless native diagram HTML, isolated from the authoring control DOM.
   * This separate policy does not relax FourPart's literal static-SVG policy.
   */
  static diagram({ artifact: ref, bytes }, { maximumBytes = 1048576, title = 'Diagram palette preview' } = {}) {
    artifact(ref); bytesView(bytes, maximumBytes);
    assert(ref.media_type === 'text/html' && ref.profile.id === 'regen.diagram-preview/1'
      && ref.bytes === bytes.length, 'exact native diagram preview required');
    const source = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
    assert(!source.includes('\0') && !/<!entity|<\?xml/i.test(source), 'diagram declarations forbidden');
    const tags = new Set(['html', 'head', 'meta', 'title', 'style', 'body', 'main', 'header', 'footer',
      'section', 'article', 'div', 'figure', 'figcaption', 'p', 'span', 'strong', 'em', 'small',
      'h1', 'h2', 'h3', 'h4', 'h5', 'details', 'summary', 'pre', 'code', 'dl', 'dt', 'dd',
      'ul', 'ol', 'li', 'svg', 'desc', 'defs', 'marker', 'path', 'line', 'polyline', 'polygon',
      'rect', 'circle', 'ellipse', 'g', 'text', 'tspan']);
    // Reject resource-bearing markup before an HTML parser can observe it.
    for (const match of source.matchAll(/<\s*\/?\s*([A-Za-z][A-Za-z0-9:-]*)\b/g)) {
      assert(tags.has(match[1].toLowerCase()), 'active or external diagram preview element');
    }
    const checkCss = css => {
      assert(!/[\\&]/.test(css) && !/@import\b|(?:image-set|image|src|paint)\s*\(/i.test(css),
        'escaped or external preview CSS');
      for (const match of css.matchAll(/url\s*\(([^)]*)\)/gi)) {
        const value = match[1].trim().replace(/^(['"])(.*)\1$/, '$2');
        assert(/^#[A-Za-z0-9_-]+$/.test(value) || /^data:font\/woff2;base64,[A-Za-z0-9+/]+=*$/.test(value),
          'only local markers and inline WOFF2 fonts are allowed');
      }
    };
    for (const match of source.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style\s*>/gi)) checkCss(match[1]);
    for (const match of source.matchAll(/\b(?:style|fill|stroke|filter|mask|clip-path|marker-start|marker-end)\s*=\s*(?:"([^"]*)"|'([^']*)')/gi)) {
      checkCss(match[1] ?? match[2]);
    }
    const doc = new DOMParser().parseFromString(source, 'text/html');
    const nodes = [...doc.querySelectorAll('*')], ids = new Set(), references = [];
    assert(nodes.length <= 10000 && doc.querySelector('svg[role="img"]'), 'bounded accessible diagram required');
    for (const node of nodes) {
      assert(tags.has(node.localName) && ['http://www.w3.org/1999/xhtml', 'http://www.w3.org/2000/svg'].includes(node.namespaceURI),
        'unadmitted preview element');
      for (const attribute of node.attributes) {
        assert(!attribute.name.toLowerCase().startsWith('on') && !['src', 'srcset', 'href', 'xlink:href', 'action', 'formaction'].includes(attribute.name),
          'unadmitted preview behavior');
        if (attribute.name === 'id') { assert(attribute.value && !ids.has(attribute.value), 'duplicate preview identity'); ids.add(attribute.value); }
        if (attribute.name === 'aria-labelledby') references.push(...attribute.value.split(/\s+/));
        for (const match of attribute.value.matchAll(/url\(#([A-Za-z0-9_-]+)\)/g)) references.push(match[1]);
      }
      if (node.localName === 'meta' && node.hasAttribute('http-equiv')) {
        assert(node.getAttribute('http-equiv').toLowerCase() === 'content-security-policy', 'preview redirects forbidden');
      }
    }
    assert(references.every(id => ids.has(id)), 'dangling preview reference');
    const frame = document.createElement('iframe'); frame.setAttribute('sandbox', '');
    frame.title = title; frame.referrerPolicy = 'no-referrer'; frame.setAttribute('loading', 'eager');
    const csp = "default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src 'none'; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
    // The wrapper adds an independent first policy; original export bytes are
    // retained separately and are never reconstructed from this preview DOM.
    frame.srcdoc = `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="referrer" content="no-referrer"><title>Diagram preview</title></head><body>${source}</body></html>`;
    frame.dataset.previewDigest = ref.sha256;
    return frame;
  }
  /** Exact native diagram SVG stays an image in an opaque, script-free frame.
   * The host owns camera geometry; neither source SVG nor its CSS enters host DOM.
   */
  static diagramImage({ artifact: ref, bytes }, { maximumBytes = 4194304, title = 'Native diagram camera' } = {}) {
    artifact(ref); bytesView(bytes, maximumBytes);
    assert(ref.media_type === 'image/svg+xml' && ref.profile.id === 'regen.diagram-preview/1'
      && ref.bytes === bytes.length, 'exact native diagram image required');
    const source = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
    assert(source.startsWith('<svg ') && source.endsWith('</svg>') && !source.includes('\0'), 'native diagram SVG image required');
    const frame = document.createElement('iframe'); frame.setAttribute('sandbox', '');
    frame.title = title; frame.referrerPolicy = 'no-referrer'; frame.setAttribute('loading', 'eager');
    frame.tabIndex = -1; // Host camera owns keyboard navigation; the image frame has no controls.
    const csp = "default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
    const imageSource = `data:image/svg+xml,${encodeURIComponent(source)}`;
    frame.srcdoc = `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="referrer" content="no-referrer"><style>html,body{margin:0;width:100%;height:100%;overflow:hidden}img{display:block;width:100%;height:100%;object-fit:contain}</style><title>Native diagram camera</title></head><body><img src="${imageSource}" alt="Native diagram palette preview"></body></html>`;
    frame.nativeImageSource = imageSource;
    frame.dataset.previewDigest = ref.sha256;
    return frame;
  }
  static stage({ artifact: ref, bytes, policy = null }, { maximumBytes = 8388608, title = 'Inert read-only preview' } = {}) {
    artifact(ref); bytesView(bytes, maximumBytes);
    assert(bytes.length === ref.bytes && ['text/plain', 'text/html'].includes(ref.media_type), 'verified inert artifact required');
    const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes);
    assert(!text.includes('\0'), 'inert preview NUL');
    if (ref.media_type === 'text/html') {
      assert(ref.profile.id === 'regen.html-inert/text-only-v1' && policy, 'observed native networkless text-only policy required');
      artifact(policy.artifact); bytesView(policy.bytes, 16384);
      assert(policy.artifact.media_type === 'application/json' && policy.artifact.sha256 === ref.profile.sha256
        && policy.artifact.bytes === policy.bytes.length
        && strictMetadata(policy.bytes).profile === ref.profile.id, 'observed native inert policy binding');
      // The caller supplies bytes already digest-verified by the admitted resource
      // stage. Native typed renderer/source custody, not this label, grants the role.
    }
    const frame = document.createElement('iframe'); frame.setAttribute('sandbox', '');
    frame.title = title; frame.referrerPolicy = 'no-referrer'; frame.setAttribute('loading', 'eager');
    // Independent first policy, not an authored/injected policy. No src URL, script,
    // network, same-origin, forms, popup, download, message-to-action bridge or navigation.
    const csp = "default-src 'none'; script-src 'none'; style-src 'none'; img-src 'none'; font-src 'none'; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
    frame.srcdoc = `<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="referrer" content="no-referrer"><title>Inert preview</title></head><body>${ref.media_type === 'text/plain' ? `<pre>${escape(text)}</pre>` : text}</body></html>`;
    return frame;
  }
}
