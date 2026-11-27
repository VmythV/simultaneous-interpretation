// 报告页的少量交互（内联进导出的 HTML）。没有脚本时报告也能完整阅读：两页内容依次显示，时间链接用锚点跳转。
(function () {
  "use strict";
  var root = document.documentElement;
  root.classList.add("js");
  // 嵌在应用窗口里时（iframe）不显示打印按钮：应用里用「在浏览器中打开」再打印
  if (window.self !== window.top) root.classList.add("embedded");
  var reportId = root.getAttribute("data-report") || "report";
  var savedScroll = 0;

  // ── 报告 / 原文记录 切换 ──
  function setTab(tab) {
    root.setAttribute("data-tab", tab);
    document.querySelectorAll(".tabs [data-tab]").forEach(function (b) {
      b.setAttribute("aria-selected", String(b.getAttribute("data-tab") === tab));
    });
  }
  setTab("report");

  function jump(id) {
    if (root.getAttribute("data-tab") === "report") savedScroll = window.scrollY;
    setTab("transcript");
    var back = document.querySelector('[data-action="back"]');
    if (back) back.hidden = false;
    var el = document.getElementById("e-" + id);
    if (!el) return;
    el.scrollIntoView({ block: "center" });
    el.classList.remove("flash");
    void el.offsetWidth;
    el.classList.add("flash");
  }

  // ── 待办勾选：只存在本机浏览器 ──
  var KEY = "tingyi-todos-" + reportId;
  var done = {};
  try {
    done = JSON.parse(localStorage.getItem(KEY) || "{}") || {};
  } catch (_) {
    done = {};
  }
  document.querySelectorAll("input[data-todo]").forEach(function (box) {
    var k = box.getAttribute("data-todo");
    box.checked = !!done[k];
    box.addEventListener("change", function () {
      done[k] = box.checked;
      try {
        localStorage.setItem(KEY, JSON.stringify(done));
      } catch (_) {}
    });
  });

  function copyText(text, onDone) {
    function fallback() {
      var ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      try {
        document.execCommand("copy");
      } catch (_) {}
      document.body.removeChild(ta);
      onDone();
    }
    if (navigator.clipboard && window.isSecureContext) navigator.clipboard.writeText(text).then(onDone, fallback);
    else fallback();
  }

  function copyTodos(btn) {
    var lines = [];
    document.querySelectorAll(".todo").forEach(function (li) {
      var box = li.querySelector("input");
      lines.push("- [" + (box && box.checked ? "x" : " ") + "] " + li.getAttribute("data-md"));
    });
    var label = btn.querySelector(".label");
    copyText(lines.join("\n"), function () {
      if (!label) return;
      var old = label.textContent;
      label.textContent = "已复制";
      setTimeout(function () {
        label.textContent = old;
      }, 1500);
    });
  }

  // ── 点击 ──
  document.addEventListener("click", function (e) {
    var t = e.target;
    if (!(t instanceof Element)) return;
    var tab = t.closest(".tabs [data-tab]");
    if (tab) {
      setTab(tab.getAttribute("data-tab"));
      window.scrollTo(0, 0);
      return;
    }
    var j = t.closest("a[data-jump]");
    if (j) {
      e.preventDefault();
      jump(j.getAttribute("data-jump"));
      return;
    }
    // 页内锚点（目录、话题名）：直接滚动，不改地址（嵌在应用里时更稳）
    var anchor = t.closest('a[href^="#"]');
    if (anchor && !anchor.hasAttribute("data-jump")) {
      var target = document.getElementById(anchor.getAttribute("href").slice(1));
      if (target) {
        e.preventDefault();
        if (target.closest("#transcript")) setTab("transcript");
        target.scrollIntoView({ behavior: "smooth", block: "start" });
      }
      return;
    }
    var mm = t.closest("[data-mm]");
    if (mm) {
      var wrap = document.querySelector(".mm-wrap");
      if (wrap) wrap.classList.toggle("actual", mm.getAttribute("data-mm") === "actual");
      document.querySelectorAll("[data-mm]").forEach(function (b) {
        b.setAttribute("aria-pressed", String(b === mm));
      });
      return;
    }
    var a = t.closest("[data-action]");
    if (!a) return;
    var act = a.getAttribute("data-action");
    if (act === "print") window.print();
    else if (act === "copy-todos") copyTodos(a);
    else if (act === "back") {
      setTab("report");
      window.scrollTo(0, savedScroll);
      a.hidden = true;
    }
  });

  // ── 悬停提示：分段条 data-tip、讨论热度十字线 ──
  var tip = document.querySelector(".tip");
  var activeChart = null;
  function showTip(text, x, y) {
    if (!tip) return;
    tip.textContent = text;
    tip.hidden = false;
    var r = tip.getBoundingClientRect();
    var left = Math.max(8, Math.min(x + 14, window.innerWidth - r.width - 8));
    var top = y + 18;
    if (top + r.height > window.innerHeight - 8) top = y - r.height - 12;
    tip.style.left = left + "px";
    tip.style.top = top + "px";
  }
  function hideCross() {
    if (!activeChart) return;
    activeChart.querySelector(".cross").setAttribute("visibility", "hidden");
    activeChart.querySelector(".dot").setAttribute("visibility", "hidden");
    activeChart = null;
  }
  function onActivity(svg, e) {
    if (!svg._d) svg._d = JSON.parse(svg.getAttribute("data-series"));
    var d = svg._d;
    var m = svg.getScreenCTM();
    if (!m) return false;
    var pt = svg.createSVGPoint();
    pt.x = e.clientX;
    pt.y = e.clientY;
    var p = pt.matrixTransform(m.inverse());
    if (p.x < d.L || p.x > d.L + d.plotW) return false;
    var i = Math.max(0, Math.min(d.n - 1, Math.floor(((p.x - d.L) / d.plotW) * d.n)));
    var x = d.L + ((i + 0.5) / d.n) * d.plotW;
    if (activeChart && activeChart !== svg) hideCross();
    activeChart = svg;
    var cross = svg.querySelector(".cross");
    var dot = svg.querySelector(".dot");
    cross.setAttribute("x1", x);
    cross.setAttribute("x2", x);
    cross.setAttribute("visibility", "visible");
    dot.setAttribute("cx", x);
    dot.setAttribute("cy", d.ys[i]);
    dot.setAttribute("visibility", "visible");
    showTip(d.tips[i], e.clientX, e.clientY);
    return true;
  }
  document.addEventListener("mousemove", function (e) {
    var t = e.target instanceof Element ? e.target : null;
    var el = t && t.closest("[data-tip]");
    if (el) {
      hideCross();
      showTip(el.getAttribute("data-tip"), e.clientX, e.clientY);
      return;
    }
    var svg = t && t.closest("svg[data-series]");
    if (svg && onActivity(svg, e)) return;
    hideCross();
    if (tip) tip.hidden = true;
  });

  // ── 目录高亮当前章节 ──
  var links = document.querySelectorAll(".toc a[href^='#']");
  if ("IntersectionObserver" in window && links.length) {
    var byId = {};
    links.forEach(function (a) {
      byId[a.getAttribute("href").slice(1)] = a;
    });
    var obs = new IntersectionObserver(
      function (list) {
        list.forEach(function (en) {
          if (!en.isIntersecting) return;
          links.forEach(function (l) {
            l.classList.remove("active");
          });
          var a = byId[en.target.id];
          if (a) a.classList.add("active");
        });
      },
      { rootMargin: "-80px 0px -70% 0px" },
    );
    Object.keys(byId).forEach(function (id) {
      var el = document.getElementById(id);
      if (el) obs.observe(el);
    });
  }
})();
