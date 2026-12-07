// Vex docs: hash routing between module pages, the source view, search, outline and theme.
(() => {
  "use strict";
  const $ = (sel, root = document) => root.querySelector(sel);
  const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
  const store = {
    get(k) { try { return localStorage.getItem(k); } catch { return null; } },
    set(k, v) { try { localStorage.setItem(k, v); } catch { /* storage unavailable */ } },
  };

  const baseTitle = document.title;
  const pages = $$("[data-page]");
  const home = $("#home");
  const sourcePage = $("#source");
  const toc = $("#toc");
  const tocList = $("#toc ul");
  let current = null;
  let currentFile = null;

  // ---------- theme ----------
  const themeBtn = $("#theme-btn");
  const savedTheme = store.get("vexdoc-theme");
  if (savedTheme === "light" || savedTheme === "dark") document.documentElement.dataset.theme = savedTheme;
  themeBtn.addEventListener("click", () => {
    const root = document.documentElement;
    const dark = root.dataset.theme ? root.dataset.theme === "dark" : matchMedia("(prefers-color-scheme: dark)").matches;
    root.dataset.theme = dark ? "light" : "dark";
    store.set("vexdoc-theme", root.dataset.theme);
  });

  // ---------- mobile navigation ----------
  const menuBtn = $("#menu-btn");
  const setNav = (open) => {
    document.body.classList.toggle("nav-open", open);
    menuBtn.setAttribute("aria-expanded", String(open));
  };
  menuBtn.addEventListener("click", () => setNav(!document.body.classList.contains("nav-open")));
  document.addEventListener("click", (e) => {
    if (document.body.classList.contains("nav-open") && !e.target.closest("#sidebar, #menu-btn")) setNav(false);
  });

  // ---------- sidebar resize ----------
  const sidebar = $("#sidebar");
  const resizer = $("#sidebar-resizer");
  if (sidebar && resizer) {
    const MIN_W = 180;
    const DEFAULT_W = 248;
    const maxW = () => Math.max(MIN_W, Math.min(640, Math.floor(window.innerWidth * 0.5)));
    const clampW = (w) => Math.round(Math.min(maxW(), Math.max(MIN_W, w)));
    const applyW = (w, save = false) => {
      const clamped = clampW(w);
      document.documentElement.style.setProperty("--sidebar-w", `${clamped}px`);
      resizer.setAttribute("aria-valuenow", String(clamped));
      if (save) store.set("vexdoc-sidebar-w", String(clamped));
      return clamped;
    };
    const savedW = parseInt(store.get("vexdoc-sidebar-w"), 10);
    if (Number.isFinite(savedW)) applyW(savedW);

    let dragging = false;
    let startX = 0;
    let startW = DEFAULT_W;
    let lastW = DEFAULT_W;

    resizer.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      dragging = true;
      startX = e.clientX;
      startW = sidebar.getBoundingClientRect().width;
      lastW = startW;
      resizer.setPointerCapture(e.pointerId);
      document.body.classList.add("resizing");
    });
    resizer.addEventListener("pointermove", (e) => {
      if (!dragging) return;
      lastW = applyW(startW + (e.clientX - startX));
    });
    const stopDrag = () => {
      if (!dragging) return;
      dragging = false;
      document.body.classList.remove("resizing");
      store.set("vexdoc-sidebar-w", String(Math.round(lastW)));
    };
    resizer.addEventListener("pointerup", stopDrag);
    resizer.addEventListener("pointercancel", stopDrag);
    resizer.addEventListener("dblclick", () => applyW(DEFAULT_W, true));
    resizer.addEventListener("keydown", (e) => {
      const step = e.shiftKey ? 48 : 16;
      const cur = sidebar.getBoundingClientRect().width;
      if (e.key === "ArrowLeft") { e.preventDefault(); applyW(cur - step, true); }
      else if (e.key === "ArrowRight") { e.preventDefault(); applyW(cur + step, true); }
      else if (e.key === "Home") { e.preventDefault(); applyW(DEFAULT_W, true); }
    });
  }

  // ---------- module tree ----------
  // A module name inside a <summary> navigates (and expands) instead of toggling; the caret toggles.
  for (const a of $$(".tree summary a")) {
    a.addEventListener("click", (e) => {
      e.preventDefault();
      a.closest("details").open = true;
      if (location.hash !== a.hash) location.hash = a.hash;
    });
  }

  // ---------- pages ----------
  function show(page) {
    if (current === page) return;
    pages.forEach((p) => { p.hidden = p !== page; });
    current = page;
    $$(".tree a.active").forEach((a) => a.classList.remove("active"));
    const mod = page.dataset.module;
    if (mod) {
      const link = $(`.tree a[data-m="${CSS.escape(mod)}"]`);
      if (link) {
        link.classList.add("active");
        for (let d = link.closest("details"); d; d = d.parentElement.closest("details")) d.open = true;
        const box = $("#sidebar").getBoundingClientRect();
        const r = link.getBoundingClientRect();
        if (r.top < box.top + 40 || r.bottom > box.bottom - 40) link.scrollIntoView({ block: "center" });
      }
    }
    document.title = page.dataset.title ? `${page.dataset.title} · ${baseTitle}` : baseTitle;
    buildToc(page);
    renderMermaid(page);
  }

  function flash(el) {
    el.classList.remove("flash");
    void el.offsetWidth;
    el.classList.add("flash");
  }

  function showSource(spec) {
    const cut = spec.lastIndexOf(":");
    const file = cut > 4 ? spec.slice(4, cut) : spec.slice(4);
    const line = cut > 4 ? parseInt(spec.slice(cut + 1), 10) || 1 : 1;
    const tpl = $$("template[data-file]").find((t) => t.dataset.file === file);
    if (!tpl) return false;
    if (currentFile !== file) {
      $("#src-code").innerHTML = tpl.innerHTML;
      $("#src-title").textContent = file;
      currentFile = file;
    }
    sourcePage.dataset.title = file;
    current = null;
    show(sourcePage);
    $$("#src-code .line.hl").forEach((l) => l.classList.remove("hl"));
    const target = $(`#src-code .line[data-n="${line}"]`);
    if (target) {
      target.classList.add("hl");
      target.scrollIntoView({ block: "center" });
    }
    return true;
  }

  function route() {
    setNav(false);
    closeResults();
    const hash = decodeURIComponent(location.hash.slice(1));
    if (hash.startsWith("src:") && showSource(hash)) return;
    const el = hash ? document.getElementById(hash) : null;
    const page = (el && el.closest("[data-page]")) || home;
    show(page);
    if (el && el !== page) {
      el.scrollIntoView({ block: "start" });
      flash(el);
    } else {
      window.scrollTo(0, 0);
    }
  }
  window.addEventListener("hashchange", route);

  // ---------- outline ----------
  let spy = null;
  function buildToc(page) {
    tocList.textContent = "";
    if (spy) spy.disconnect();
    const entries = [];
    if (page.classList.contains("spec") || page.classList.contains("tutorial") || page.classList.contains("guide")) {
      for (const h of $$(".prose h2[id], .prose h3[id]", page)) entries.push({ name: h.textContent, id: h.id, el: h, sub: h.tagName === "H3" });
    }
    for (const group of $$(":scope > .group", page)) {
      const title = $(".group-title", group);
      if (title) entries.push({ group: title.textContent, id: title.id });
      for (const item of $$(":scope > .item", group)) entries.push({ name: item.dataset.name, id: item.id, el: item });
    }
    toc.classList.toggle("empty", entries.length === 0);
    const links = new Map();
    for (const e of entries) {
      const li = document.createElement("li");
      const a = document.createElement("a");
      a.href = "#" + e.id;
      if (e.group) {
        li.className = "toc-group";
        li.textContent = e.group;
      } else {
        a.textContent = e.name;
        if (e.sub) li.className = "toc-sub";
        li.appendChild(a);
        links.set(e.el, a);
      }
      tocList.appendChild(li);
    }
    if (!links.size || !("IntersectionObserver" in window)) return;
    const visible = new Set();
    spy = new IntersectionObserver((records) => {
      for (const r of records) r.isIntersecting ? visible.add(r.target) : visible.delete(r.target);
      let first = null;
      for (const el of links.keys()) if (visible.has(el)) { first = el; break; }
      if (!first) return;
      links.forEach((a, el) => a.classList.toggle("active", el === first));
      const a = links.get(first);
      const box = toc.getBoundingClientRect();
      const r = a.getBoundingClientRect();
      if (r.top < box.top || r.bottom > box.bottom) a.scrollIntoView({ block: "nearest" });
    }, { rootMargin: "-64px 0px -55% 0px" });
    links.forEach((_, el) => spy.observe(el));
  }

  // ---------- copy buttons ----------
  for (const pre of $$("pre.code")) {
    if (!navigator.clipboard) break;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "copy-btn";
    btn.textContent = "Copy";
    btn.addEventListener("click", () => {
      navigator.clipboard.writeText($("code", pre).innerText).then(() => {
        btn.textContent = "Copied";
        setTimeout(() => { btn.textContent = "Copy"; }, 1200);
      }, () => {});
    });
    pre.appendChild(btn);
  }

  // ---------- search ----------
  const input = $("#q");
  const results = $("#results");
  let index = [];
  try { index = JSON.parse($("#search-data").textContent); } catch { index = []; }
  const rows = index.map(([name, kind, module, anchor, summary]) => ({
    name, kind, module, anchor, summary,
    lname: name.toLowerCase(),
    last: name.toLowerCase().split(".").pop(),
    full: (module ? module + "." + name : name).toLowerCase(),
    lsum: (summary || "").toLowerCase(),
  }));
  let selected = 0;
  let shown = [];

  function termScore(r, t) {
    if (r.last === t) return 100;
    if (r.lname === t) return 96;
    if (r.last.startsWith(t)) return 80 - Math.min(r.last.length - t.length, 20) * 0.5;
    if (r.lname.includes(t)) return 60;
    if (r.full.includes(t)) return 45;
    if (r.lsum.includes(t)) return 12;
    return 0;
  }

  function search(q) {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!terms.length) return [];
    const out = [];
    for (const r of rows) {
      let total = 0;
      for (const t of terms) {
        const s = termScore(r, t);
        if (!s) { total = 0; break; }
        total += s;
      }
      if (total) out.push([total + (r.kind === "module" ? 3 : 0) - r.full.length * 0.01, r]);
    }
    out.sort((a, b) => b[0] - a[0]);
    return out.slice(0, 14).map((x) => x[1]);
  }

  function highlightName(name, q) {
    const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
    const t = q.trim().toLowerCase().split(/\s+/)[0] || "";
    const i = t ? name.toLowerCase().lastIndexOf(t) : -1;
    if (i < 0) return esc(name);
    return esc(name.slice(0, i)) + "<mark>" + esc(name.slice(i, i + t.length)) + "</mark>" + esc(name.slice(i + t.length));
  }

  function renderResults() {
    const q = input.value;
    shown = search(q);
    results.textContent = "";
    if (!q.trim()) { closeResults(); return; }
    if (!shown.length) {
      results.innerHTML = '<li class="r-empty">No results</li>';
    }
    shown.forEach((r, i) => {
      const li = document.createElement("li");
      const a = document.createElement("a");
      a.href = "#" + r.anchor;
      a.setAttribute("role", "option");
      a.setAttribute("aria-selected", String(i === selected));
      const sep = (r.kind === "spec" || r.kind === "tutorial" || r.kind === "guide") ? " › " : ".";
      const mod = r.module ? `<span class="r-mod">${r.module}${sep}</span>` : "";
      a.innerHTML = `<span class="r-kind">${r.kind}</span><span class="r-name">${mod}${highlightName(r.name, q)}</span><span class="r-sum"></span>`;
      $(".r-sum", a).textContent = r.summary || "";
      a.addEventListener("mousedown", (e) => e.preventDefault());
      a.addEventListener("click", () => { input.blur(); closeResults(); });
      li.appendChild(a);
      results.appendChild(li);
    });
    results.hidden = false;
  }

  function closeResults() {
    results.hidden = true;
  }

  function select(i) {
    const links = $$("a", results);
    if (!links.length) return;
    selected = (i + links.length) % links.length;
    links.forEach((a, j) => a.setAttribute("aria-selected", String(j === selected)));
    links[selected].scrollIntoView({ block: "nearest" });
  }

  input.addEventListener("input", () => { selected = 0; renderResults(); });
  input.addEventListener("focus", () => { if (input.value.trim()) renderResults(); });
  input.addEventListener("blur", () => setTimeout(closeResults, 120));
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); select(selected + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); select(selected - 1); }
    else if (e.key === "Enter") {
      const r = shown[selected];
      if (r) { location.hash = r.anchor; input.blur(); closeResults(); }
    } else if (e.key === "Escape") { input.value = ""; closeResults(); input.blur(); }
  });
  document.addEventListener("keydown", (e) => {
    const typing = e.target.closest("input, textarea, [contenteditable]");
    if (!typing && (e.key === "/" || e.key === "s") && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      input.focus();
      input.select();
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      input.focus();
      input.select();
    }
  });

  // ---------- diagrams ----------
  let mermaidLoading;
  let diagramId = 0;
  function loadMermaid() {
    if (!mermaidLoading) {
      mermaidLoading = new Promise((resolve, reject) => {
        const script = document.createElement("script");
        script.src = "https://cdn.jsdelivr.net/npm/mermaid@11/dist/mermaid.min.js";
        script.onload = () => resolve(window.mermaid);
        script.onerror = () => {
          script.remove();
          reject();
        };
        document.head.appendChild(script);
      }).then((mermaid) => {
        const theme = document.documentElement.dataset.theme
          || (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
        mermaid.initialize({
          startOnLoad: false,
          suppressErrorRendering: true,
          theme: theme === "dark" ? "dark" : "default",
        });
        return mermaid;
      }).catch(() => {
        mermaidLoading = undefined;
      });
    }
    return mermaidLoading;
  }

  async function renderMermaid(page) {
    const nodes = $$("pre.mermaid:not([data-processed])", page);
    if (!nodes.length) return;
    const mermaid = await loadMermaid();
    if (!mermaid) return;
    for (const node of nodes) {
      if (current !== page) break;
      if (node.hasAttribute("data-processed")) continue;
      node.setAttribute("data-processed", "true");
      try {
        // Mermaid measures the SVG in the document body, even if the user switches pages.
        const { svg, bindFunctions } = await mermaid.render(`vex-diagram-${++diagramId}`, node.textContent);
        node.innerHTML = svg;
        bindFunctions?.(node);
      } catch {
        // Keep the original diagram text if Mermaid cannot render it.
      }
    }
  }

  route();
})();
