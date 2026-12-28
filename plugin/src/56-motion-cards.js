const signed = (n) => (n > 0 ? "+" + n : String(n));
const weeklyLine = (w) => "done this week " + w.current + " (" + signed(w.delta) + ")";
const latencyText = (secs) => (secs === null ? "–" : secs >= 3600 ? Math.trunc(secs / 3600) + "h" : Math.trunc(secs / 60) + "m");

Object.assign(BoardView.prototype, {
  motionOf(slug) {
    const m = this.motion;
    return (m && (slug === "all" ? m.all : m.bySlug[slug])) || null;
  },
  motionCards(parent) {
    const slug = this.plugin.settings.project;
    safeCard(this, parent, "Motion", (card) => this.heatBody(card, this.motionOf(slug)));
    safeCard(this, parent, "Harnesses", (card) => this.harnessBody(card, this.motionOf(slug)));
    safeCard(this, parent, "KPI", (card) => this.kpiBody(card));
  },
  heatBody(card, m) {
    const head = card.createDiv({ cls: "medha-card-head" });
    head.createEl("h2", { text: "Motion · last 12 weeks" });
    if (!m) return card.createDiv({ cls: "medha-empty", text: "Motion could not be computed." });
    head.createSpan({ cls: "medha-count", text: m.heat.total + " run events" });
    const grid = card.createDiv({ cls: "medha-heat" });
    for (const c of m.heat.cells) {
      const cls = "medha-heat-cell is-l" + c.level + (c.future ? " is-future" : "");
      grid.createDiv({ cls, attr: { title: c.date + " · " + c.count + (c.count === 1 ? " event" : " events") } });
    }
    const legend = card.createDiv({ cls: "medha-heat-legend" });
    legend.createSpan({ text: "less" });
    for (let level = 0; level <= 4; level++) legend.createDiv({ cls: "medha-heat-cell is-l" + level });
    legend.createSpan({ text: "more" });
  },
  harnessBody(card, m) {
    card.createDiv({ cls: "medha-card-head" }).createEl("h2", { text: "Harnesses" });
    if (!m || !m.table.length) return card.createDiv({ cls: "medha-empty", text: "No tasks yet." });
    const table = card.createDiv({ cls: "medha-table" });
    const head = table.createDiv({ cls: "medha-tr is-harness is-head" });
    for (const c of ["Harness", "Runs", "Done", "Pass", "Review", "Blocked", "Median", "Last run"]) head.createDiv({ text: c });
    for (const r of m.table) {
      const tr = table.createDiv({ cls: "medha-tr is-harness" });
      const cells = [r.harness, r.runs, r.done, Math.round(r.pass_rate * 100) + "%", r.review, r.blocked, latencyText(r.median_latency_s), m.last[r.harness] || "–"];
      for (const text of cells) tr.createDiv({ text: String(text) });
    }
  },
  kpiBody(card) {
    const s = this.plugin.settings;
    card.createDiv({ cls: "medha-card-head" }).createEl("h2", { text: "KPI by round" });
    const shown = this.projects.filter((p) => (s.project === "all" || p.slug === s.project) && (this.motionOf(p.slug) || { points: [] }).points.length);
    if (!shown.length) return card.createDiv({ cls: "medha-empty", text: "no rounds yet" });
    for (const p of shown) {
      const points = this.motionOf(p.slug).points;
      const last = points[points.length - 1];
      const box = card.createDiv({ cls: "medha-kpi" });
      box.createDiv({ cls: "medha-kpi-label", text: p.name + " · round " + last.round + " · kpi " + last.kpi + " · " + last.delta });
      this.kpiLine(box, points);
    }
  },
  kpiLine(box, points) {
    const [w, h, pad] = [240, 56, 6];
    const values = points.map((p) => p.kpi);
    const [lo, hi] = [Math.min(...values), Math.max(...values)];
    const x = (i) => (points.length === 1 ? w / 2 : pad + (i * (w - 2 * pad)) / (points.length - 1));
    const y = (v) => (hi === lo ? h / 2 : h - pad - ((v - lo) * (h - 2 * pad)) / (hi - lo));
    const svg = box.createSvg("svg", { cls: "medha-kpi-chart", attr: { viewBox: "0 0 " + w + " " + h, role: "img", "aria-label": "kpi per round" } });
    svg.createSvg("polyline", { attr: { points: points.map((p, i) => x(i) + "," + y(p.kpi)).join(" "), fill: "none", stroke: "currentColor", "stroke-width": 2 } });
    points.forEach((p, i) => {
      const dot = svg.createSvg("circle", { attr: { cx: x(i), cy: y(p.kpi), r: 3, fill: "currentColor" } });
      dot.createSvg("title", { text: "round " + p.round + " · kpi " + p.kpi + " · delta " + p.delta + " · " + p.ended });
    });
  }
});
