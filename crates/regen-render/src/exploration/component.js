/* SPDX-License-Identifier: Apache-2.0
 * Local presentation state only. No fetch, storage, execution or authority. */
(() => {
  "use strict";
  const plain = value => value !== null && typeof value === "object" && !Array.isArray(value) && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);
  const coordinates = value => value.split(/[\t\n\v\f\r ,]+/).filter(Boolean).map(Number);
  const initialize = root => {
    if (root.dataset.rgeReady) return;
    root.dataset.rgeReady = "true";
    const all = selector => [...root.querySelectorAll(selector)];
    const ids = new Map(all("[id]").map(item => [item.id, item])); ids.set(root.id, root);
    const moments = all("[data-rge-moment]");
    const nodes = all("[data-rge-node]");
    const investigation = root.querySelector("[data-rge-start]");
    const investigationIntro = root.querySelector("[data-rge-investigation-intro]");
    const storyIndex = root.querySelector(".rge-index");
    const returnStory = root.querySelector("[data-rge-return-story]");
    const inspectors = all("[data-rge-inspector]");
    const phaseIds = new Set(all("[data-rge-phase-record]").map(item => item.dataset.rgePhaseRecord));
    const layerIds = new Set(all("[data-rge-layer]").map(item => item.dataset.rgeLayer));
    const anchorIds = new Set(inspectors.map(item => item.dataset.rgeInspector));
    const tools = root.querySelector("[data-rge-tools]");
    const status = root.querySelector("[data-rge-status]");
    const image = root.querySelector(".rge-scene [data-rge-scene]");
    const viewport = root.querySelector(".rge-viewport");
    const markers = all("[data-rge-point]");
    for (const marker of markers) {
      marker.id = `${root.id}-focus-${marker.hash.slice(1)}`;
      const target = ids.get(marker.hash.slice(1)); if (target) ids.set(marker.id, target);
    }
    const markerByHash = new Map(markers.map(marker=>[marker.hash,marker]));
    const picker = root.querySelector("[data-rge-layer-picker]");
    const back = root.querySelector("[data-rge-back]");
    const forward = root.querySelector("[data-rge-forward]");
    const overview = root.querySelector("[data-rge-overview]");
    const transcriptButton = root.querySelector("[data-rge-transcript]");
    let picture = null; let lastDrawing = "";
    if (image) {
      try {
        picture = new DOMParser().parseFromString(decodeURIComponent(image.getAttribute("src").slice("data:image/svg+xml,".length)), "image/svg+xml");
        if (picture.querySelector("parsererror")) picture = null;
        else if (!picture.documentElement.getAttribute("viewBox")) picture = null;
      } catch (_) { picture = null; }
    }
    const scene = viewport?.querySelector("[data-rge-canvas]");
    const pane = document.createElement("section"); pane.className = "rge-context"; pane.setAttribute("aria-label", "Scene selection");
    const paneTitle = document.createElement(`h${Number(root.dataset.rgeHeadingLevel)+1}`), paneBody = document.createElement("div"), paneSource = document.createElement("a");
    paneTitle.dataset.rgeHeading = ""; paneTitle.className = "rge-heading";
    paneTitle.textContent = "Select a scene anchor"; paneSource.textContent = "More detail"; paneSource.dataset.rgeFull = ""; paneSource.hidden = true;
    const close = document.createElement("button"); close.type = "button";
    pane.append(close,paneTitle,paneBody,paneSource); viewport?.closest("figure")?.after(pane);
    const dimensions = scene ? coordinates(scene.dataset.rgeCanvas) : [];
    let selectionOrigin = null, recordOrigin = null;
    const camera = scene ? window.RegenViewport.mount(viewport, {
      surface:scene,world:[0,0,...dimensions],options:JSON.parse(scene.dataset.rgvOptions || "{}"),
      onOptions:options => { pane.hidden = !options.inspector; },
      onPick:([x,y],radius) => {
        let closest=null,distance=radius;
        for(const marker of markers){const [px,py]=coordinates(marker.dataset.rgePoint), delta=Math.hypot(px-x,py-y);if(delta<=distance){closest=marker;distance=delta;}}
        selectionOrigin = closest;
        return closest ? navigate(ids.get(closest.hash.slice(1)),false,false) : false;
      }
    }) : null;
    camera?.inspect(pane,close);
    const sceneOptions = root.querySelector('.rge-scene-options');
    if (sceneOptions) window.RegenContainScroll(sceneOptions);
    if (camera && sceneOptions) {
      const workspace = viewport.closest('.rgv-workspace');
      workspace.append(sceneOptions);
      sceneOptions.append(workspace.querySelector('.rgv-options'));
    }
    const cameras = new Map();
    let cameraKey = "";
    let cameraSave = null;
    viewport?.addEventListener("scroll", () => {
      if (!root.classList.contains("rge-enhanced") || cameraSave !== null) return;
      cameraSave = requestAnimationFrame(() => { cameraSave = null; if (cursor>=0) trail[cursor]=snapshot(); saveNavigation(true,false); });
    },{passive:true});
    let transcript = false;
    let currentMoment = moments[0] || null;
    let currentNode = nodes.find(node => node.id === root.querySelector("[data-rge-start]")?.dataset.rgeStart) || null;
    let currentTarget = currentMoment || currentNode || root;
    let phase = currentTarget.dataset.rgePhase || phaseIds.values().next().value || "";
    let layer = currentTarget.dataset.rgeSelectedLayer || "";
    let anchor = currentTarget.dataset.rgeAnchor || "";
    let investigating = !currentMoment && !!currentNode;
    let trail = []; let cursor = -1; let traversal = 0; let cue = null;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const staticMotion = new URL(location.href).searchParams.get("motion") === "static";
    const cancelCue = () => { if (cue) { cue.cancel(); cue = null; } };
    reduced.addEventListener("change", cancelCue);
    document.addEventListener("visibilitychange", cancelCue);
    let still = false, closing = false, fullRecord = null, touch = null, lastTap = null, lastClick = null, deepAt = -Infinity, suppressTap = null;
    const sourceReturn = document.createElement("button"); sourceReturn.type = "button"; sourceReturn.textContent = "Back to summary";
    sourceReturn.addEventListener("click", () => {
      fullRecord?.remove(); fullRecord = null; sourceReturn.remove(); draw();
      (recordOrigin?.isConnected ? recordOrigin : selectionOrigin)?.focus({preventScroll:true}); recordOrigin = null;
    });
    const openDetail = target => {
      if (!target?.hasAttribute("data-rge-inspector")) return false;
      if (currentTarget !== target || anchor !== target.dataset.rgeInspector) navigate(target, false, false);
      const request = new CustomEvent("regen:exploration-detail", {bubbles:true,cancelable:true,
        detail:{anchor:target.dataset.rgeInspector,target:target.id}});
      if (!root.dispatchEvent(request)) {
        deepAt = performance.now(); lastClick = null; lastTap = null; return true;
      }
      recordOrigin = document.activeElement;
      fullRecord?.remove(); fullRecord = target.cloneNode(true); fullRecord.removeAttribute('id');
      for (const item of fullRecord.querySelectorAll('[id]')) item.removeAttribute('id');
      paneBody.replaceChildren(sourceReturn,fullRecord); fullRecord.open = true; paneSource.hidden = true;
      // The reader asked for the full record: it opens even where an automatic card would offer Show details.
      camera?.refresh({explicit:true}); pane.scrollTop = 0; sourceReturn.focus({preventScroll:true});
      deepAt = performance.now(); lastClick = null; lastTap = null;
      return true;
    };
    const reveal = target => {
      for (let parent = target.parentElement; parent && parent !== root; parent = parent.parentElement) if (parent.tagName === "DETAILS") parent.open = true;
      if (target.tagName === "DETAILS") target.open = true;
    };
    const orient = (target, focus = true) => {
      cancelCue();
      const request = focus ? new CustomEvent("regen:exploration-orient",
        {bubbles:true,cancelable:true,detail:{target:target.id || null}}) : null;
      if (focus && root.dispatchEvent(request)) {
        const heading = target.matches(".rge-viewport") ? target : target.querySelector("[data-rge-heading],summary") || target;
        if (!heading.hasAttribute("tabindex")) heading.tabIndex = -1;
        heading.focus({preventScroll: true});
      }
      if (!staticMotion && !reduced.matches && !document.hidden && target.animate) {
        cue = target.animate([{outline: "2px solid currentColor", outlineOffset: "6px"}, {outline: "2px solid transparent", outlineOffset: "10px"}], {duration: 180, easing: "cubic-bezier(.16,1,.3,1)"});
        const active = cue; cue.finished.then(() => { if (cue === active) cue = null; }, () => {});
      }
    };
    const inspector = () => inspectors.find(item => item.dataset.rgeInspector === anchor);
    const historyButtons = () => { back.hidden = cursor <= 0; forward.hidden = cursor >= trail.length-1; };
    const draw = () => {
      markers.forEach(marker => {
        const [px,py] = coordinates(marker.dataset.rgePoint);
        marker.style.left = `${px/dimensions[0]*100}%`; marker.style.top = `${py/dimensions[1]*100}%`;
        if (marker.hash === `#${inspector()?.id}`) marker.setAttribute("aria-current", "location"); else marker.removeAttribute("aria-current");
      });
      const selected = inspector();
      overview.hidden = !selected;
      paneTitle.textContent = selected?.querySelector("summary")?.textContent || "Select a scene anchor";
      fullRecord = null; paneBody.replaceChildren(); paneSource.hidden = !selected;
      if (selected) {
        paneSource.href = `#${selected.id}`;
        const record = [...selected.querySelectorAll("[data-rge-state]")].find(item=>item.dataset.rgeState===phase);
        if (record) for (const child of record.children) paneBody.append(child.cloneNode(true));
      }
      const connections = [], neighbours = new Set();
      for (const source of inspectors) {
        const state = [...source.querySelectorAll("[data-rge-state]")].find(item=>item.dataset.rgeState===phase);
        const point = markerByHash.get(`#${source.id}`);
        if (!point) continue;
        for (const target of state?.querySelectorAll('a[data-rge-go="anchor"]') || []) {
          const next = markerByHash.get(target.hash); if (!next) continue;
          connections.push([...coordinates(point.dataset.rgePoint),...coordinates(next.dataset.rgePoint)]);
          if (selected === source) neighbours.add(ids.get(next.hash.slice(1)));
          if (selected?.id === next.hash.slice(1)) neighbours.add(source);
        }
      }
      camera?.relations(connections);
      camera?.context(!!selected);
      const nextKey = `${phase}|${anchor}`;
      if (camera && nextKey !== cameraKey) {
        if (cameraKey) cameras.set(cameraKey,camera.snapshot());
        const first = !cameraKey; cameraKey = nextKey;
        // A press on the drawing and Close details keep the reader's camera; other ways to a place restore its own.
        const holding = still || closing, saved = holding ? null : cameras.get(cameraKey);
        if (!saved && !holding && (first || !selected)) camera.reset();
        const crop = item => coordinates(item.dataset.rgeCrop);
        if (saved) camera.restore(saved);
        camera.selection(selected ? [crop(selected)] : [], {reframe:!saved && !first && !holding, around:[...neighbours].map(crop), others:selected ? inspectors.map(crop) : []});
      } else if (selected) camera?.refresh();
      if (!picture || !image) return;
      const step = !investigating ? currentMoment?.dataset.rgeStep : "";
      const signature = `${phase}|${layer}|${step}`;
      if (signature === lastDrawing) return;
      const svg = picture.documentElement;
      svg.setAttribute("width",String(dimensions[0])); svg.setAttribute("height",String(dimensions[1]));
      svg.style.setProperty("width",`${dimensions[0]}px`,"important"); svg.style.setProperty("height",`${dimensions[1]}px`,"important");
      // Only a detached natively admitted document is edited. No source node is
      // inserted in the host DOM; the result remains an isolated passive image.
      const override = [...svg.children].at(-1);
      if (!override || override.localName !== "style") return;
      override.textContent = "*{animation:none!important;transition:none!important}[data-phase],[data-book-act],[data-risk-layer]{display:none!important}" +
        (phase ? `[data-phase="${phase}"]{display:inline!important}` : "") +
        (layer ? `[data-risk-layer="${layer}"]{display:inline!important}` : "") +
        (step !== undefined && step !== "" ? `[data-book-act="${step}"]{display:inline!important}` : "");
      image.src = "data:image/svg+xml," + encodeURIComponent(new XMLSerializer().serializeToString(picture));
      camera?.image(image.src);
      const label = image.closest("figure").querySelector("figcaption").textContent;
      image.alt = inspector() ? `${label}, ${inspector().querySelector("summary").textContent}; ${phase || "base scene"}` : label;
      lastDrawing = signature;
    };
    const paint = () => {
      moments.forEach(item => { item.hidden = !transcript && (investigating || item !== currentMoment); });
      nodes.forEach(item => { item.hidden = !transcript && (!investigating || item !== currentNode); });
      if (storyIndex) storyIndex.hidden = !transcript && investigating;
      if (investigationIntro) investigationIntro.hidden = !transcript && investigating;
      if (returnStory) { returnStory.hidden = !investigating || !currentMoment; if (currentMoment) returnStory.href = `#${currentMoment.id}`; }
      const mode = transcript ? "transcript" : investigating ? "investigation" : "story";
      if (investigation && root.dataset.rgeMode !== mode) investigation.open = transcript || investigating;
      root.dataset.rgeMode = mode;
      root.toggleAttribute("data-rge-inspecting", !!anchor && currentTarget.hasAttribute("data-rge-inspector"));
      if (root.dataset.rgeCurrent !== currentTarget.id) root.dataset.rgeCurrent = currentTarget.id;
      all("[data-rge-go=moment]").forEach(link => {
        if (!investigating && currentMoment && link.hash === `#${currentMoment.id}`) link.setAttribute("aria-current", "step"); else link.removeAttribute("aria-current");
      });
      all("[data-rge-state]").forEach(item => { item.hidden = !transcript && !!phase && item.dataset.rgeState !== phase; });
      historyButtons();
      transcriptButton.textContent = transcript ? "Focused reading" : "Transcript";
      transcriptButton.setAttribute("aria-label", transcript ? "Return to focused reading" : "Read complete transcript");
      transcriptButton.setAttribute("aria-pressed", String(transcript));
      if (picker) picker.value = layer;
      draw();
    };
    const snapshot = () => ({id: currentTarget.id, phase, layer, anchor, moment: currentMoment?.id || null, node: currentNode?.id || null, investigating, transcript, camera:camera?.snapshot() || null});
    const initial = snapshot();
    const valid = item => plain(item) && ids.has(item.id) && typeof item.phase === "string" && (!item.phase || phaseIds.has(item.phase)) && typeof item.layer === "string" && (!item.layer || layerIds.has(item.layer)) && typeof item.anchor === "string" && (!item.anchor || anchorIds.has(item.anchor)) && (item.moment === null || moments.some(moment => moment.id === item.moment)) && (item.node === null || nodes.some(node => node.id === item.node)) && typeof item.investigating === "boolean" && typeof item.transcript === "boolean";
    const remember = () => {
      trail = trail.slice(0,cursor+1); trail.push(snapshot());
      if (trail.length > 256) trail.shift(); cursor = trail.length-1;
      historyButtons();
    };
    const saveNavigation = (replace = false, fragment = true) => {
      const previous = window.history.state;
      let state = previous;
      if (previous === null || plain(previous)) {
        const scopes = plain(previous?.regenExploration) ? previous.regenExploration : {};
        state = {...previous, regenExploration: {...scopes, [root.id]: {trail, cursor, traversal, position: snapshot()}}};
      }
      const url = new URL(location.href);
      if (fragment) url.hash = currentTarget.hasAttribute("data-rge-inspector")
        ? markers.find(marker=>marker.hash===`#${currentTarget.id}`)?.id || currentTarget.id : currentTarget.id;
      // Opaque host history state is preserved unchanged, never coerced.
      window.history[replace ? "replaceState" : "pushState"](state,"",url);
    };
    const apply = (item, focus) => {
      currentTarget = ids.get(item.id); currentMoment = ids.get(item.moment) || null; currentNode = ids.get(item.node) || null;
      phase = item.phase; layer = item.layer; anchor = item.anchor; investigating = item.investigating; transcript = item.transcript;
      if (!currentTarget.hasAttribute("data-rge-inspector")) reveal(currentTarget);
      paint(); if (item.camera) camera?.restore(item.camera);
      if (focus) orient(currentTarget.hasAttribute("data-rge-inspector") ? pane : currentTarget, !currentTarget.hasAttribute("data-rge-inspector"));
      status.textContent = currentTarget.querySelector("[data-rge-heading],summary")?.textContent || "Reading position changed";
    };
    const navigate = (target, replace = false, focus = true) => {
      if (!target || !root.contains(target)) return false;
      if (cursor>=0) { trail[cursor]=snapshot(); saveNavigation(true,false); }
      if (target.hasAttribute("data-rge-node")) {
        if (traversal >= 1024) { status.textContent = "Local traversal limit reached. Use Back or read the complete transcript; open the page in a new tab to start another reading session."; return false; }
        currentNode = target; investigating = true; traversal += 1;
      }
      if (target.hasAttribute("data-rge-moment")) { currentMoment = target; investigating = false; }
      if (target.hasAttribute("data-rge-moment") || target.hasAttribute("data-rge-node")) {
        phase = target.dataset.rgePhase || phase; anchor = target.dataset.rgeAnchor || ""; layer = target.dataset.rgeSelectedLayer || "";
      }
      if (target.dataset.rgeInspector) anchor = target.dataset.rgeInspector;
      if (target.dataset.rgeLayer) layer = target.dataset.rgeLayer;
      currentTarget = target; apply({...snapshot(),camera:null},focus);
      if (!still && target.hasAttribute("data-rge-inspector")) camera?.reveal([coordinates(target.dataset.rgeCrop)]);
      remember(); saveNavigation(replace); return true;
    };
    const route = (focus = true) => {
      const target = ids.get(location.hash.slice(1));
      const stored = plain(window.history.state?.regenExploration) ? window.history.state.regenExploration[root.id] : null;
      if (plain(stored) && Array.isArray(stored.trail) && stored.trail.length > 0 && stored.trail.length <= 256 && stored.trail.every(valid) && Number.isInteger(stored.cursor) && stored.cursor >= 0 && stored.cursor < stored.trail.length && Number.isInteger(stored.traversal) && stored.traversal >= 0 && stored.traversal <= 1024 && valid(stored.position) && (!target || stored.position.id === target.id)) {
        trail = stored.trail.slice(); cursor = stored.cursor; traversal = Math.max(traversal,stored.traversal); apply(stored.position,focus && !!target); return;
      }
      if (target) navigate(target,true,focus);
      else if (!location.hash) { trail = [initial]; cursor = 0; apply(initial,focus); }
    };
    tools.hidden = false; overview.hidden = !image;
    const reading = root.querySelector('.rge-reading');
    window.RegenContainScroll?.(reading);
    if (camera) {
      const figure = viewport.closest('figure');
      const bar = document.createElement('div'); bar.className = 'rge-scene-bar';
      figure.prepend(bar); bar.append(tools);
      // A host may dock the header inside the scrolling story. Keep its boundary above both tracks.
      const boundary = root.querySelector('.rge-boundary'), place = document.createComment('boundary');
      root.addEventListener('rg-full-resize', () => {
        if (!boundary) return;
        if (root.hasAttribute('data-rg-full')) { boundary.before(place); root.prepend(boundary); }
        else if (place.parentNode) place.replaceWith(boundary);
      });
      root.addEventListener('rg-full-escape', event => {
        if (!inspector()) return;
        event.preventDefault();
        // Focus on the page (after a press on the bar's plain text) keeps the key from the explorer: close here.
        if (!root.contains(document.activeElement)) (fullRecord ? sourceReturn : close).click();
      });
      window.RegenFullScreen(root, bar);
      reading.append(...root.querySelectorAll(':scope > .rge-records,:scope > .rge-exercises'));
    }
    all("[data-rge-scene-tools]").forEach(item => { item.hidden = false; });
    root.classList.add("rge-enhanced");
    root.addEventListener("click", event => {
      if (event.defaultPrevented) return;
      const full = event.target.closest("[data-rge-full]");
      if (full && inspector()) { event.preventDefault(); openDetail(inspector()); return; }
      if (event.detail > 1 && lastClick && performance.now()-lastClick.time < 600
        && viewport?.contains(event.target) && Math.hypot(event.clientX-lastClick.x,event.clientY-lastClick.y)<24) { event.preventDefault(); return; }
      const link = event.target.closest("a[data-rge-go]");
      if (!link || !root.contains(link) || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const target = ids.get(link.hash.slice(1));
      if (target) {
        if (target.hasAttribute("data-rge-inspector")) selectionOrigin = link;
        event.preventDefault(); if (link.hasAttribute("data-rge-return-story")) transcript = false;
        if (viewport?.contains(link)) lastClick = {target,x:event.clientX,y:event.clientY,time:performance.now()};
        // A press on an anchor in the drawing keeps the drawing where it is: the anchor stays under the pointer.
        still = !!viewport?.contains(link);
        try { navigate(target, false, !target.hasAttribute("data-rge-inspector")); } finally { still = false; }
      }
    });
    root.addEventListener("dblclick", event => {
      if (performance.now()-deepAt < 600 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      const prior = lastClick && performance.now()-lastClick.time < 600 && viewport?.contains(event.target)
        && Math.hypot(event.clientX-lastClick.x,event.clientY-lastClick.y)<24 ? lastClick.target : null;
      const marker = event.target.closest("[data-rge-point]");
      if (openDetail(prior || (marker && ids.get(marker.hash.slice(1))))) event.preventDefault();
    });
    root.addEventListener("keydown", event => {
      const marker = event.target.closest("[data-rge-point]");
      if (event.key === "Enter" && event.shiftKey && marker) { event.preventDefault(); openDetail(ids.get(marker.hash.slice(1))); }
      else if (event.key === "Escape" && fullRecord) { event.preventDefault(); sourceReturn.click(); }
      else if (event.key === "Escape" && inspector()) { event.preventDefault(); close.click(); }
    });
    root.addEventListener("pointerdown", event => {
      if (event.pointerType !== "touch") return;
      if (touch) { touch = null; lastTap = null; return; }
      const marker = event.target.closest("[data-rge-point]");
      touch = viewport?.contains(event.target) ? {id:event.pointerId,target:marker && ids.get(marker.hash.slice(1)),x:event.clientX,y:event.clientY} : null;
    });
    root.addEventListener("pointermove", event => {
      if (touch && touch.id === event.pointerId && Math.hypot(event.clientX-touch.x,event.clientY-touch.y)>8) { touch = null; lastTap = null; }
    });
    root.addEventListener("pointerup", event => {
      if (!touch || touch.id !== event.pointerId) return;
      const tap = touch; touch = null;
      if (lastTap && performance.now()-lastTap.time < 400 && Math.hypot(tap.x-lastTap.x,tap.y-lastTap.y)<24) {
        suppressTap = {x:tap.x,y:tap.y,time:performance.now()}; openDetail(lastTap.target);
      } else lastTap = tap.target ? {...tap,time:performance.now()} : null;
    });
    const cancelTap = () => { touch = null; lastTap = null; };
    for (const type of ["pointercancel","lostpointercapture"]) root.addEventListener(type,cancelTap);
    document.addEventListener("visibilitychange",cancelTap);
    root.addEventListener("click", event => {
      if (suppressTap && performance.now()-suppressTap.time < 600 && Math.hypot(event.clientX-suppressTap.x,event.clientY-suppressTap.y)<24) {
        suppressTap = null; event.preventDefault(); event.stopImmediatePropagation();
      }
    },true);
    back.addEventListener("click", () => { if (cursor > 0) { apply(trail[--cursor],true); saveNavigation(); } });
    forward.addEventListener("click", () => { if (cursor+1 < trail.length) { apply(trail[++cursor],true); saveNavigation(); } });
    const change = (target, focus = true) => { paint(); remember(); orient(target,focus); saveNavigation(); };
    overview.addEventListener("click", () => { anchor = ""; camera?.reset(); change(viewport); status.textContent = "Whole illustrative scene"; });
    close.addEventListener("click", () => {
      const origin = selectionOrigin?.isConnected ? selectionOrigin : markers.find(marker => marker.hash === `#${inspector()?.id}`);
      closing = true;
      try { anchor = ""; change(viewport,false); status.textContent = "Selection cleared."; } finally { closing = false; }
      selectionOrigin = null;
      const r = origin?.getBoundingClientRect(), p = viewport.getBoundingClientRect();
      const inside = r && r.width && r.height && r.left >= 0 && r.right <= innerWidth && r.top >= 0 && r.bottom <= innerHeight &&
        (!viewport.contains(origin) || r.left >= p.left && r.right <= p.right && r.top >= p.top && r.bottom <= p.bottom);
      (inside ? origin : viewport).focus({preventScroll:true});
    });
    transcriptButton.addEventListener("click", () => {
      transcript = !transcript; change(investigating ? currentNode || currentTarget : currentMoment || currentTarget); });
    picker?.addEventListener("change", () => { layer = layerIds.has(picker.value) ? picker.value : ""; change(viewport,false); });
    window.addEventListener("hashchange", () => route());
    window.addEventListener("popstate", () => route());
    window.addEventListener("pagehide", () => { cancelCue(); saveNavigation(true,false); });
    window.addEventListener("pageshow", () => route(false));
    let beforePrint = [];
    window.addEventListener("beforeprint", () => { cancelCue(); beforePrint = all("details").map(item => [item,item.open]); beforePrint.forEach(([item]) => { item.open = true; }); });
    window.addEventListener("afterprint", () => { beforePrint.forEach(([item,open]) => { item.open = open; }); beforePrint = []; });
    if (location.hash && ids.has(location.hash.slice(1))) route(false);
    else { remember(); paint(); saveNavigation(true,false); }
    const rememberHeight = () => {
      const height = reading.offsetHeight;
      if (height > 0) reading.style.setProperty('--rge-reading-height', `${height}px`);
      return height > 0;
    };
    if (!rememberHeight()) {
      const observer = new ResizeObserver(() => { if (rememberHeight()) observer.disconnect(); });
      observer.observe(reading);
    }
  };
  const start = () => document.querySelectorAll("[data-rge-exploration]").forEach(initialize);
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded",start,{once:true}); else start();
})();
