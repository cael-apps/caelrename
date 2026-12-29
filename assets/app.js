(() => {
  "use strict";

  const boot = window.__BOOT__ || {};
  const UI = window.CaelUI;
  const I18n = window.CaelI18n;

  function tr(key, fallback, vars) {
    if (I18n && typeof I18n.t === "function") {
      const translated = I18n.t(key, vars);
      if (translated !== key || fallback === undefined) {
        return translated;
      }
    }
    if (typeof fallback === "string" && vars && typeof vars === "object") {
      return fallback.replace(/\{([A-Za-z0-9_]+)\}/g, (match, name) =>
        Object.hasOwn(vars, name) ? String(vars[name]) : match,
      );
    }
    return fallback !== undefined ? fallback : key;
  }

  if (I18n && typeof I18n.init === "function") {
    I18n.init(boot.i18n);
  }

  const ROW_HEIGHT = 32;
  const HEADER_HEIGHT = 28;
  const OVERSCAN = 18;
  const PAGE_LIMIT = 200;

  const DEFAULT_COLUMN_ORDER = ["state", "before", "after", "notes"];
  const DIFF_COLUMNS = {
    state: {
      key: "state",
      i18nKey: "caelrename.table.col_state",
      fallback: "State",
      defaultTrack: "110px",
      minWidth: 76,
      maxWidth: 280,
    },
    before: {
      key: "before",
      i18nKey: "caelrename.table.col_before",
      fallback: "Before",
      defaultTrack: "minmax(180px, 1fr)",
      minWidth: 120,
      maxWidth: 900,
    },
    after: {
      key: "after",
      i18nKey: "caelrename.table.col_after",
      fallback: "After",
      defaultTrack: "minmax(180px, 1fr)",
      minWidth: 120,
      maxWidth: 900,
    },
    notes: {
      key: "notes",
      i18nKey: "caelrename.table.col_notes",
      fallback: "Notes",
      defaultTrack: "minmax(160px, 0.9fr)",
      minWidth: 100,
      maxWidth: 800,
    },
  };

  function sanitizeColumnOrder(raw) {
    const out = [];
    if (Array.isArray(raw)) {
      for (const item of raw) {
        const key = typeof item === "string" ? item : "";
        if (Object.hasOwn(DIFF_COLUMNS, key) && !out.includes(key)) {
          out.push(key);
        }
      }
    }
    for (const key of DEFAULT_COLUMN_ORDER) {
      if (!out.includes(key)) {
        out.push(key);
      }
    }
    return out;
  }

  function sanitizeColumnWidths(raw) {
    const out = {};
    if (raw && typeof raw === "object" && !Array.isArray(raw)) {
      for (const key of DEFAULT_COLUMN_ORDER) {
        if (!Object.hasOwn(raw, key)) continue;
        const n = Number(raw[key]);
        if (!Number.isFinite(n) || n < 0) continue;
        const def = DIFF_COLUMNS[key];
        out[key] = Math.max(def.minWidth, Math.min(def.maxWidth, Math.round(n)));
      }
    }
    return out;
  }

  const RULE_KINDS = [
    { kind: "find_replace", label: "Find & Replace" },
    { kind: "regex_replace", label: "Regex Replace (linear)" },
    { kind: "case", label: "Change Case" },
    { kind: "counter", label: "Zero-Padded Counter" },
    { kind: "insert_template", label: "Insert Date / EXIF / Audio Tag" },
    { kind: "trim_pad_slice", label: "Trim / Pad / Slice" },
    { kind: "extension", label: "Extension Edit" },
    { kind: "remove_chars", label: "Remove Characters" },
  ];

  const TEMPLATE_TOKENS = [
    "{date:modified}",
    "{date:created}",
    "{exif:date}",
    "{exif:datetime}",
    "{exif:camera}",
    "{exif:iso}",
    "{audio:track}",
    "{audio:artist}",
    "{audio:album}",
    "{audio:title}",
    "{audio:year}",
    "{parent}",
    "{n:03}",
  ];

  const state = {
    config: {
      theme_mode: "system",
      color_theme: "default",
      accent_light: "default",
      accent_dark: "default",
      ui_font: "default",
      mono_font: "default",
      boost_contrast: false,
      backdrop_blur: false,
      match_titlebar_color: true,
      mica_backdrop: false,
      gpu_acceleration: false,
      show_ram_metrics: false,
      always_on_top: false,
      show_hidden: false,
      include_files: true,
      include_folders: false,
      recursive: false,
      max_journal_entries: 50,
      sidebar_width: 340,
      zoom_percent: 100,
      ...(boot.config || {}),
    },
    themes: Array.isArray(boot.themes) ? boot.themes : [],
    themeWarnings: Array.isArray(boot.theme_warnings) ? boot.theme_warnings : [],
    recent: Array.isArray(boot.recent_display) ? boot.recent_display : [],
    presets: Array.isArray(boot.presets) ? boot.presets : [],
    presetWarnings: Array.isArray(boot.preset_warnings) ? boot.preset_warnings : [],
    journal: Array.isArray(boot.journal) ? boot.journal : [],
    effectiveTheme: boot.effective_theme || "light",
    userFonts: boot.user_fonts || { generation: 0, families: [], faces: [], warnings: [] },
    systemFonts: null,
    loadingSystemFonts: false,
    activeFontPrefsApi: null,
    activeThemeActionsApi: null,
    activeAccentPrefsApi: null,
    rules: [],
    nextRuleSeq: 1,
    folderLoaded: false,
    rootPath: "",
    rootDisplay: "",
    hiddenSubdirCount: 0,
    skippedSymlinks: 0,
    skippedErrors: 0,
    truncated: false,
    planGen: 0,
    queryId: 0,
    summary: null,
    totalFiltered: 0,
    rowCacheOffset: 0,
    rowCache: [],
    lastRequestedOffset: -1,
    filterText: "",
    filterStatus: "all",
    rulesDebounce: 0,
    filterDebounce: 0,
    scrollTimer: 0,
    lastRamBytes: null,
    ramTimer: 0,
    dragRuleIdx: -1,
    colOrder: sanitizeColumnOrder(boot.config?.column_order),
    colWidths: sanitizeColumnWidths(boot.config?.column_widths),
  };

  function postIpc(action, payload = {}) {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify({ action, ...payload }));
    }
  }

  function triggerRescan() {
    if (!state.folderLoaded) return;
    const btn = document.getElementById("btn-rescan");
    if (btn && UI && typeof UI.spinIconButton === "function") {
      UI.spinIconButton(btn);
    }
    postIpc("rescan");
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function formatBytes(bytes) {
    if (I18n && typeof I18n.formatBytes === "function") {
      return I18n.formatBytes(bytes);
    }
    const n = Number(bytes) || 0;
    if (n < 1024) return `${n} B`;
    const units = ["KB", "MB", "GB", "TB"];
    let val = n / 1024;
    let i = 0;
    while (val >= 1024 && i < units.length - 1) {
      val /= 1024;
      i++;
    }
    return `${val.toFixed(1)} ${units[i]}`;
  }

  function formatEpoch(epoch) {
    const n = Number(epoch);
    if (!Number.isFinite(n) || n <= 0) return "";
    const d = new Date(n * 1000);
    if (I18n && typeof I18n.formatDate === "function") {
      return I18n.formatDate(d, { dateStyle: "medium", timeStyle: "short" });
    }
    return d.toISOString().replace("T", " ").slice(0, 16);
  }

  function clampZoom(val) {
    const n = Number(val);
    if (!Number.isFinite(n)) return 100;
    return Math.max(50, Math.min(250, Math.round(n)));
  }

  function applyZoomScale() {
    const pct = clampZoom(state.config.zoom_percent);
    state.config.zoom_percent = pct;
    document.documentElement.style.setProperty("--zoom-scale", String(pct / 100));
  }

  function setZoom(nextPct) {
    const pct = clampZoom(nextPct);
    state.config.zoom_percent = pct;
    applyZoomScale();
    postIpc("set_pref", { key: "zoom_percent", value: pct });
    renderToolbar();
  }

  function themeModeLabel(mode) {
    if (mode === "light") return tr("caelrename.menu.theme_light", "Light");
    if (mode === "dark") return tr("caelrename.menu.theme_dark", "Dark");
    return tr("caelrename.menu.theme_system", "System");
  }

  function setThemeMode(mode) {
    state.config.theme_mode = mode;
    postIpc("set_pref", { key: "theme_mode", value: mode });
    renderToolbar();
  }

  function cycleThemeMode() {
    const order = ["system", "light", "dark"];
    const cur = order.indexOf(state.config.theme_mode);
    const next = order[(cur + 1) % order.length];
    setThemeMode(next);
  }

  function applyThemePayload(msg) {
    const html = document.documentElement;
    if (msg.effective_theme) {
      state.effectiveTheme = msg.effective_theme;
      html.setAttribute("data-theme", msg.effective_theme);
    }
    if (msg.theme_mode) {
      html.setAttribute("data-theme-mode", msg.theme_mode);
      state.config.theme_mode = msg.theme_mode;
    }
    html.setAttribute("data-contrast", msg.boost_contrast ? "high" : "standard");
    html.setAttribute("data-backdrop-blur", msg.backdrop_blur ? "on" : "off");
    if (typeof msg.css === "string") {
      let styleEl = document.getElementById("cael-theme-style");
      if (!styleEl) {
        styleEl = document.createElement("style");
        styleEl.id = "cael-theme-style";
        document.head.appendChild(styleEl);
      }
      styleEl.textContent = msg.css;
      UI?.clearAccentPreviewCss?.();
    }
    state.activeAccentPrefsApi?.sync({
      accentLight: state.config.accent_light,
      accentDark: state.config.accent_dark,
      effectiveTheme: state.effectiveTheme,
    });
    renderToolbar();
  }

  function syncRamTimer() {
    if (state.ramTimer) {
      clearInterval(state.ramTimer);
      state.ramTimer = 0;
    }
    if (state.config.show_ram_metrics) {
      postIpc("request_ram_metrics");
      state.ramTimer = setInterval(() => {
        postIpc("request_ram_metrics");
      }, 4000);
    } else {
      state.lastRamBytes = null;
    }
    renderStatusBar();
  }

  function defaultRuleSpec(kind) {
    switch (kind) {
      case "regex_replace":
        return { kind, pattern: "", replace: "", case_sensitive: false, target: "stem" };
      case "case":
        return { kind, mode: "lower", target: "stem" };
      case "counter":
        return { kind, start: 1, step: 1, pad_width: 3, position: "prefix", separator: "_" };
      case "insert_template":
        return { kind, template: "{date:modified}", position: "prefix", separator: "_" };
      case "trim_pad_slice":
        return {
          kind,
          trim_whitespace: true,
          trim_chars: "",
          slice_start: null,
          slice_end: null,
          pad_side: "left",
          pad_len: 0,
          pad_char: "0",
          target: "stem",
        };
      case "extension":
        return { kind, mode: "lower", value: "" };
      case "remove_chars":
        return { kind, chars: "", collapse_spaces: true, target: "stem" };
      default:
        return {
          kind: "find_replace",
          find: "",
          replace: "",
          case_sensitive: false,
          target: "stem",
        };
    }
  }

  function ruleKindLabel(kind) {
    const found = RULE_KINDS.find((r) => r.kind === kind);
    return found ? found.label : kind;
  }

  function scheduleRulesUpdate() {
    if (state.rulesDebounce) clearTimeout(state.rulesDebounce);
    state.rulesDebounce = setTimeout(() => {
      state.rulesDebounce = 0;
      postIpc("update_rules", {
        plan_gen: state.planGen,
        rules: state.rules,
        filter_text: state.filterText,
        filter_status: state.filterStatus,
      });
    }, 90);
  }

  function sendPreviewQuery(offset) {
    if (!state.folderLoaded) return;
    const safeOffset = Math.max(0, Math.floor(offset));
    if (safeOffset === state.lastRequestedOffset) return;
    state.lastRequestedOffset = safeOffset;
    state.queryId += 1;
    postIpc("query_preview", {
      query_id: state.queryId,
      plan_gen: state.planGen,
      offset: safeOffset,
      limit: PAGE_LIMIT,
      filter_text: state.filterText,
      filter_status: state.filterStatus,
    });
  }

  function addRule(kind) {
    const id = `r-${state.nextRuleSeq++}`;
    state.rules.push({ id, enabled: true, spec: defaultRuleSpec(kind) });
    renderRules();
    scheduleRulesUpdate();
  }

  function moveRule(fromIdx, toIdx) {
    if (fromIdx < 0 || toIdx < 0 || fromIdx >= state.rules.length || toIdx >= state.rules.length) {
      return;
    }
    if (fromIdx === toIdx) return;
    const [item] = state.rules.splice(fromIdx, 1);
    state.rules.splice(toIdx, 0, item);
    renderRules();
    scheduleRulesUpdate();
  }

  function renderPresetOptions() {
    const sel = document.getElementById("preset-select");
    if (!sel) return;
    const prev = sel.value;
    sel.textContent = "";
    state.presets.forEach((p) => {
      const opt = el("option", "", p.builtin ? `${p.name} (Built-in)` : p.name);
      opt.value = p.id;
      sel.appendChild(opt);
    });
    if (prev && state.presets.some((p) => p.id === prev)) {
      sel.value = prev;
    }
    updatePresetDeleteState();

    const warnBox = document.getElementById("preset-warnings");
    if (warnBox) {
      if (state.presetWarnings.length > 0) {
        warnBox.textContent = state.presetWarnings.join(" · ");
        warnBox.classList.remove("hidden");
      } else {
        warnBox.classList.add("hidden");
      }
    }
  }

  function updatePresetDeleteState() {
    const sel = document.getElementById("preset-select");
    const delBtn = document.getElementById("btn-preset-delete");
    if (!sel || !delBtn) return;
    const p = state.presets.find((item) => item.id === sel.value);
    delBtn.disabled = !p || p.builtin;
  }

  function makeSelect(options, currentValue, onChange) {
    const sel = document.createElement("select");
    options.forEach(([val, label]) => {
      const opt = el("option", "", label);
      opt.value = val;
      sel.appendChild(opt);
    });
    sel.value = currentValue;
    sel.addEventListener("change", () => onChange(sel.value));
    return sel;
  }

  function makeTextField(labelText, value, placeholder, onInput, full = false) {
    const wrap = el("div", full ? "rule-field full" : "rule-field");
    const lbl = el("label", "", labelText);
    const input = document.createElement("input");
    input.type = "text";
    input.value = value || "";
    input.placeholder = placeholder || "";
    input.spellcheck = false;
    input.autocomplete = "off";
    input.addEventListener("input", () => onInput(input.value));
    wrap.appendChild(lbl);
    wrap.appendChild(input);
    return { wrap, input };
  }

  function makeNumberField(labelText, value, minVal, onInput) {
    const wrap = el("div", "rule-field");
    const lbl = el("label", "", labelText);
    const input = document.createElement("input");
    input.type = "number";
    if (value !== null && value !== undefined) input.value = String(value);
    if (minVal !== null) input.min = String(minVal);
    input.addEventListener("input", () => onInput(input.value));
    wrap.appendChild(lbl);
    wrap.appendChild(input);
    return wrap;
  }

  function makeCheckbox(labelText, checked, onChange) {
    const lbl = el("label", "rule-field-check full");
    const chk = document.createElement("input");
    chk.type = "checkbox";
    chk.checked = Boolean(checked);
    chk.addEventListener("change", () => onChange(chk.checked));
    lbl.appendChild(chk);
    lbl.appendChild(el("span", "", labelText));
    return lbl;
  }

  function renderRuleFields(rule) {
    const s = rule.spec;
    const grid = el("div", "rule-fields");
    const targetOpts = [
      ["stem", "Name only"],
      ["extension", "Extension"],
      ["full_name", "Full name"],
    ];
    const posOpts = [
      ["prefix", "Prefix"],
      ["suffix", "Suffix"],
      ["replace", "Replace stem"],
    ];

    if (s.kind === "find_replace") {
      grid.appendChild(
        makeTextField(
          "Find",
          s.find,
          "old text",
          (v) => {
            s.find = v;
            scheduleRulesUpdate();
          },
          true,
        ).wrap,
      );
      grid.appendChild(
        makeTextField(
          "Replace",
          s.replace,
          "new text",
          (v) => {
            s.replace = v;
            scheduleRulesUpdate();
          },
          true,
        ).wrap,
      );
      const tWrap = el("div", "rule-field");
      tWrap.appendChild(el("label", "", "Apply to"));
      tWrap.appendChild(
        makeSelect(targetOpts, s.target || "stem", (v) => {
          s.target = v;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(tWrap);
      grid.appendChild(
        makeCheckbox("Case sensitive", s.case_sensitive, (b) => {
          s.case_sensitive = b;
          scheduleRulesUpdate();
        }),
      );
    } else if (s.kind === "regex_replace") {
      grid.appendChild(
        makeTextField(
          "Pattern (linear regex)",
          s.pattern,
          "IMG_(\\d+)",
          (v) => {
            s.pattern = v;
            scheduleRulesUpdate();
          },
          true,
        ).wrap,
      );
      grid.appendChild(
        makeTextField(
          // biome-ignore lint/suspicious/noTemplateCurlyInString: regex capture group syntax
          "Replace ($1, ${name})",
          s.replace,
          "photo_$1",
          (v) => {
            s.replace = v;
            scheduleRulesUpdate();
          },
          true,
        ).wrap,
      );
      const tWrap = el("div", "rule-field");
      tWrap.appendChild(el("label", "", "Apply to"));
      tWrap.appendChild(
        makeSelect(targetOpts, s.target || "stem", (v) => {
          s.target = v;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(tWrap);
      grid.appendChild(
        makeCheckbox("Case sensitive", s.case_sensitive, (b) => {
          s.case_sensitive = b;
          scheduleRulesUpdate();
        }),
      );
    } else if (s.kind === "case") {
      const mWrap = el("div", "rule-field");
      mWrap.appendChild(el("label", "", "Case"));
      mWrap.appendChild(
        makeSelect(
          [
            ["lower", "lowercase"],
            ["upper", "UPPERCASE"],
            ["title", "Title Case"],
            ["sentence", "Sentence case"],
            ["snake_case", "snake_case"],
            ["kebab_case", "kebab-case"],
          ],
          s.mode || "lower",
          (v) => {
            s.mode = v;
            scheduleRulesUpdate();
          },
        ),
      );
      grid.appendChild(mWrap);
      const tWrap = el("div", "rule-field");
      tWrap.appendChild(el("label", "", "Apply to"));
      tWrap.appendChild(
        makeSelect(targetOpts, s.target || "stem", (v) => {
          s.target = v;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(tWrap);
    } else if (s.kind === "counter") {
      grid.appendChild(
        makeNumberField("Start", s.start, null, (v) => {
          s.start = Number.parseInt(v, 10) || 0;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeNumberField("Step", s.step, null, (v) => {
          s.step = Number.parseInt(v, 10) || 1;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeNumberField("Pad width", s.pad_width, 0, (v) => {
          s.pad_width = Math.max(0, Math.min(16, Number.parseInt(v, 10) || 0));
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeTextField("Separator", s.separator, "_", (v) => {
          s.separator = v;
          scheduleRulesUpdate();
        }).wrap,
      );
      const pWrap = el("div", "rule-field full");
      pWrap.appendChild(el("label", "", "Position"));
      pWrap.appendChild(
        makeSelect(posOpts, s.position || "prefix", (v) => {
          s.position = v;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(pWrap);
    } else if (s.kind === "insert_template") {
      const tf = makeTextField(
        "Template",
        s.template,
        "{exif:date}_{name}",
        (v) => {
          s.template = v;
          scheduleRulesUpdate();
        },
        true,
      );
      const chips = el("div", "token-chips");
      TEMPLATE_TOKENS.forEach((tok) => {
        const chip = el("button", "token-chip", tok);
        chip.type = "button";
        chip.addEventListener("click", () => {
          s.template = `${s.template || ""}${tok}`;
          tf.input.value = s.template;
          scheduleRulesUpdate();
        });
        chips.appendChild(chip);
      });
      tf.wrap.appendChild(chips);
      grid.appendChild(tf.wrap);
      const pWrap = el("div", "rule-field");
      pWrap.appendChild(el("label", "", "Position"));
      pWrap.appendChild(
        makeSelect(posOpts, s.position || "prefix", (v) => {
          s.position = v;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(pWrap);
      grid.appendChild(
        makeTextField("Separator", s.separator, "_", (v) => {
          s.separator = v;
          scheduleRulesUpdate();
        }).wrap,
      );
    } else if (s.kind === "trim_pad_slice") {
      grid.appendChild(
        makeCheckbox("Trim whitespace", s.trim_whitespace, (b) => {
          s.trim_whitespace = b;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeTextField(
          "Trim chars",
          s.trim_chars,
          "_- ",
          (v) => {
            s.trim_chars = v;
            scheduleRulesUpdate();
          },
          true,
        ).wrap,
      );
      grid.appendChild(
        makeNumberField("Slice start", s.slice_start, 0, (v) => {
          s.slice_start = v === "" ? null : Math.max(0, Number.parseInt(v, 10) || 0);
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeNumberField("Slice end", s.slice_end, 0, (v) => {
          s.slice_end = v === "" ? null : Math.max(0, Number.parseInt(v, 10) || 0);
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeNumberField("Pad length", s.pad_len, 0, (v) => {
          s.pad_len = Math.max(0, Math.min(256, Number.parseInt(v, 10) || 0));
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(
        makeTextField("Pad char", s.pad_char, "0", (v) => {
          s.pad_char = v.slice(0, 2);
          scheduleRulesUpdate();
        }).wrap,
      );
      const sideWrap = el("div", "rule-field");
      sideWrap.appendChild(el("label", "", "Pad side"));
      sideWrap.appendChild(
        makeSelect(
          [
            ["left", "Left"],
            ["right", "Right"],
          ],
          s.pad_side || "left",
          (v) => {
            s.pad_side = v;
            scheduleRulesUpdate();
          },
        ),
      );
      grid.appendChild(sideWrap);
      const tWrap = el("div", "rule-field");
      tWrap.appendChild(el("label", "", "Apply to"));
      tWrap.appendChild(
        makeSelect(targetOpts, s.target || "stem", (v) => {
          s.target = v;
          scheduleRulesUpdate();
        }),
      );
      grid.appendChild(tWrap);
    } else if (s.kind === "extension") {
      const mWrap = el("div", "rule-field");
      mWrap.appendChild(el("label", "", "Mode"));
      mWrap.appendChild(
        makeSelect(
          [
            ["keep", "Keep"],
            ["lower", "lowercase"],
            ["upper", "UPPERCASE"],
            ["replace", "Replace"],
            ["append", "Append"],
            ["strip", "Remove"],
          ],
          s.mode || "lower",
          (v) => {
            s.mode = v;
            scheduleRulesUpdate();
          },
        ),
      );
      grid.appendChild(mWrap);
      grid.appendChild(
        makeTextField("Value", s.value, "jpg", (v) => {
          s.value = v;
          scheduleRulesUpdate();
        }).wrap,
      );
    } else if (s.kind === "remove_chars") {
      grid.appendChild(
        makeTextField(
          "Characters to remove",
          s.chars,
          "[]()!",
          (v) => {
            s.chars = v;
            scheduleRulesUpdate();
          },
          true,
        ).wrap,
      );
      grid.appendChild(
        makeCheckbox("Collapse repeated spaces", s.collapse_spaces, (b) => {
          s.collapse_spaces = b;
          scheduleRulesUpdate();
        }),
      );
    }

    return grid;
  }

  function renderRules() {
    const stack = document.getElementById("rule-stack");
    const empty = document.getElementById("rules-empty");
    if (!stack || !empty) return;
    stack.textContent = "";
    empty.classList.toggle("hidden", state.rules.length > 0);

    state.rules.forEach((rule, idx) => {
      const card = el("div", rule.enabled ? "rule-card" : "rule-card is-disabled");
      card.setAttribute("role", "listitem");
      card.draggable = true;
      card.dataset.ruleIdx = String(idx);

      card.addEventListener("dragstart", (e) => {
        state.dragRuleIdx = idx;
        card.classList.add("is-dragging");
        if (e.dataTransfer) {
          e.dataTransfer.effectAllowed = "move";
          e.dataTransfer.setData("text/plain", String(idx));
        }
      });
      card.addEventListener("dragend", () => {
        state.dragRuleIdx = -1;
        stack.querySelectorAll(".rule-card").forEach((c) => {
          c.classList.remove("is-dragging", "drop-before", "drop-after");
        });
      });
      card.addEventListener("dragover", (e) => {
        if (state.dragRuleIdx === -1 || state.dragRuleIdx === idx) return;
        e.preventDefault();
        const rect = card.getBoundingClientRect();
        const before = e.clientY < rect.top + rect.height / 2;
        card.classList.toggle("drop-before", before);
        card.classList.toggle("drop-after", !before);
      });
      card.addEventListener("dragleave", () => {
        card.classList.remove("drop-before", "drop-after");
      });
      card.addEventListener("drop", (e) => {
        e.preventDefault();
        const from = state.dragRuleIdx;
        state.dragRuleIdx = -1;
        if (from === -1 || from === idx) return;
        moveRule(from, idx);
      });

      const head = el("div", "rule-card-head");
      const handle = el("span", "rule-drag-handle", "⋮⋮");
      handle.setAttribute("aria-hidden", "true");
      const toggle = document.createElement("input");
      toggle.type = "checkbox";
      toggle.checked = rule.enabled;
      toggle.title = "Enable or disable rule";
      toggle.setAttribute("aria-label", `Enable ${ruleKindLabel(rule.spec.kind)}`);
      toggle.addEventListener("change", () => {
        rule.enabled = toggle.checked;
        card.classList.toggle("is-disabled", !rule.enabled);
        scheduleRulesUpdate();
      });

      const title = el("span", "rule-card-title", `${idx + 1}. ${ruleKindLabel(rule.spec.kind)}`);

      const upBtn = el("button", "rule-ctrl-btn", "↑");
      upBtn.type = "button";
      upBtn.disabled = idx === 0;
      upBtn.title = "Move rule up";
      upBtn.setAttribute("aria-label", "Move rule up");
      upBtn.addEventListener("click", () => moveRule(idx, idx - 1));

      const dnBtn = el("button", "rule-ctrl-btn", "↓");
      dnBtn.type = "button";
      dnBtn.disabled = idx === state.rules.length - 1;
      dnBtn.title = "Move rule down";
      dnBtn.setAttribute("aria-label", "Move rule down");
      dnBtn.addEventListener("click", () => moveRule(idx, idx + 1));

      const rmBtn = el("button", "rule-ctrl-btn", "✕");
      rmBtn.type = "button";
      rmBtn.title = "Remove rule";
      rmBtn.setAttribute("aria-label", "Remove rule");
      rmBtn.addEventListener("click", () => {
        state.rules.splice(idx, 1);
        renderRules();
        scheduleRulesUpdate();
      });

      head.appendChild(handle);
      head.appendChild(toggle);
      head.appendChild(title);
      head.appendChild(upBtn);
      head.appendChild(dnBtn);
      head.appendChild(rmBtn);
      card.appendChild(head);
      card.appendChild(renderRuleFields(rule));
      stack.appendChild(card);
    });
  }

  function renderRecentDirs() {
    const sec = document.getElementById("recent-dirs-section");
    const list = document.getElementById("recent-dirs-list");
    if (!sec || !list) return;
    list.textContent = "";
    if (!state.recent.length) {
      sec.classList.add("hidden");
      return;
    }
    sec.classList.remove("hidden");
    state.recent.forEach((item) => {
      const li = document.createElement("li");
      const btn = el("button", "recent-btn cael-ltr-isolate", item.display);
      btn.type = "button";
      btn.dir = "ltr";
      btn.addEventListener("click", () => {
        postIpc("open_folder", { path: item.path });
      });
      li.appendChild(btn);
      list.appendChild(li);
    });
  }

  function statusBadgeMeta(status) {
    switch (status) {
      case "planned":
        return ["✓", "Rename"];
      case "case_only":
        return ["Aa", "Case"];
      case "cycle":
        return ["⇄", "Cycle"];
      case "error":
        return ["!", "Error"];
      case "skipped_symlink":
        return ["⊘", "Link"];
      case "skipped_non_utf8":
        return ["?", "Bytes"];
      default:
        return ["—", "Same"];
    }
  }

  function renderSummaryBar() {
    const chips = document.getElementById("summary-chips");
    const applyBtn = document.getElementById("btn-apply-rename");
    const undoBtn = document.getElementById("btn-undo-latest");
    const errBox = document.getElementById("compile-errors");

    if (undoBtn) {
      undoBtn.disabled = state.journal.length === 0;
    }

    if (!chips) return;
    chips.textContent = "";
    const s = state.summary;
    if (!s) {
      if (applyBtn) applyBtn.disabled = true;
      return;
    }

    chips.appendChild(
      el("span", "sum-chip", tr("caelrename.count.items", "{count} items", { count: s.total_entries })),
    );
    chips.appendChild(
      el(
        "span",
        s.changed_count > 0 ? "sum-chip ok" : "sum-chip",
        tr("caelrename.count.changed", "{count} changed", { count: s.changed_count }),
      ),
    );
    if (s.error_count > 0) {
      chips.appendChild(
        el("span", "sum-chip err", tr("caelrename.count.errors", "{count} errors", { count: s.error_count })),
      );
    }
    if (s.cycle_count > 0) {
      chips.appendChild(
        el("span", "sum-chip special", tr("caelrename.count.cycles", "{count} cycles", { count: s.cycle_count })),
      );
    }
    if (s.case_only_count > 0) {
      chips.appendChild(
        el(
          "span",
          "sum-chip special",
          tr("caelrename.count.case_only", "{count} case-only", { count: s.case_only_count }),
        ),
      );
    }
    const skipped = s.skipped_symlink_count + s.skipped_non_utf8_count;
    if (skipped > 0) {
      chips.appendChild(
        el("span", "sum-chip warn", tr("caelrename.count.skipped", "{count} skipped", { count: skipped })),
      );
    }

    if (applyBtn) {
      applyBtn.disabled = !s.can_apply;
    }

    if (errBox) {
      if (Array.isArray(s.compile_errors) && s.compile_errors.length > 0) {
        errBox.textContent = s.compile_errors.map((e) => e.message).join(" · ");
        errBox.classList.remove("hidden");
      } else {
        errBox.classList.add("hidden");
      }
    }
  }

  function applyDiffColumns() {
    const preview = document.getElementById("preview-view");
    if (!preview) return;
    const tracks = state.colOrder.map((key) => {
      const w = state.colWidths[key];
      return w ? `${w}px` : DIFF_COLUMNS[key].defaultTrack;
    });
    const minWidthPx = state.colOrder.reduce(
      (sum, key) => sum + (state.colWidths[key] || DIFF_COLUMNS[key].minWidth),
      0,
    );
    preview.style.setProperty("--diff-grid-cols", tracks.join(" "));
    preview.style.setProperty("--diff-min-width", `${minWidthPx}px`);
  }

  function persistColumnOrder() {
    state.config.column_order = [...state.colOrder];
    postIpc("set_pref", { key: "column_order", value: state.colOrder });
  }

  function persistColumnWidths() {
    state.config.column_widths = { ...state.colWidths };
    postIpc("set_pref", { key: "column_widths", value: state.colWidths });
  }

  function isDefaultColumnLayout() {
    const sameOrder =
      state.colOrder.length === DEFAULT_COLUMN_ORDER.length &&
      DEFAULT_COLUMN_ORDER.every((k, i) => state.colOrder[i] === k);
    return sameOrder && Object.keys(state.colWidths).length === 0;
  }

  function moveDiffColumn(key, targetIdx, restoreFocus = false) {
    const fromIdx = state.colOrder.indexOf(key);
    if (fromIdx === -1) return;
    const clampedTo = Math.max(0, Math.min(state.colOrder.length, targetIdx));
    if (clampedTo === fromIdx || clampedTo === fromIdx + 1) return;
    const next = [...state.colOrder];
    next.splice(fromIdx, 1);
    const insertIdx = clampedTo > fromIdx ? clampedTo - 1 : clampedTo;
    next.splice(insertIdx, 0, key);
    state.colOrder = next;
    renderDiffHeader();
    applyDiffColumns();
    renderVirtualRows();
    persistColumnOrder();
    if (restoreFocus) {
      document.getElementById(`diff-col-hdr-${key}`)?.focus({ preventScroll: true });
    }
  }

  function setDiffColumnWidth(key, px, persist) {
    const def = DIFF_COLUMNS[key];
    if (!def) return;
    const clamped = Math.max(def.minWidth, Math.min(def.maxWidth, Math.round(px)));
    state.colWidths[key] = clamped;
    applyDiffColumns();
    if (persist) persistColumnWidths();
  }

  function resetDiffColumnWidth(key) {
    if (!Object.hasOwn(state.colWidths, key)) return;
    delete state.colWidths[key];
    applyDiffColumns();
    persistColumnWidths();
  }

  function resetAllDiffColumns() {
    state.colOrder = [...DEFAULT_COLUMN_ORDER];
    state.colWidths = {};
    renderDiffHeader();
    applyDiffColumns();
    renderVirtualRows();
    persistColumnOrder();
    persistColumnWidths();
  }

  function openColumnMenu(key) {
    if (!UI || typeof UI.openMenuPopover !== "function") return;
    const idx = state.colOrder.indexOf(key);
    if (idx === -1) return;
    const def = DIFF_COLUMNS[key];
    const label = tr(def.i18nKey, def.fallback);
    UI.openMenuPopover({
      kind: `col_${key}`,
      anchorId: `diff-col-hdr-${key}`,
      ariaLabel: tr("caelrename.table.col_options_aria", "{column} column options", {
        column: label,
      }),
      focusFirst: true,
      items: [
        {
          label: tr("caelrename.table.col_move_left", "Move Left"),
          shortcut: "Alt+Shift+←",
          disabled: idx === 0,
          onClick: () => moveDiffColumn(key, idx - 1, true),
        },
        {
          label: tr("caelrename.table.col_move_right", "Move Right"),
          shortcut: "Alt+Shift+→",
          disabled: idx >= state.colOrder.length - 1,
          onClick: () => moveDiffColumn(key, idx + 2, true),
        },
        {
          label: tr("caelrename.table.col_reset_width", "Reset Column Width"),
          shortcut: "Alt+0",
          disabled: !Object.hasOwn(state.colWidths, key),
          onClick: () => resetDiffColumnWidth(key),
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.reset_columns", "Reset Columns"),
          disabled: isDefaultColumnLayout(),
          onClick: () => resetAllDiffColumns(),
        },
      ],
    });
  }

  function renderDiffHeader() {
    const header = document.getElementById("diff-header");
    if (!header) return;
    header.textContent = "";

    for (const key of state.colOrder) {
      const def = DIFF_COLUMNS[key];
      const label = tr(def.i18nKey, def.fallback);
      const cell = el("div", `diff-cell diff-col-header col-${key}`);
      cell.id = `diff-col-hdr-${key}`;
      cell.setAttribute("role", "columnheader");
      cell.setAttribute("tabindex", "0");
      cell.dataset.col = key;
      cell.title = tr(
        "caelrename.table.col_reorder_hint",
        "Drag to reorder column. Right-click for column options.",
      );

      const textSpan = el("span", "diff-col-label", label);
      cell.appendChild(textSpan);

      cell.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        openColumnMenu(key);
      });

      cell.addEventListener("keydown", (e) => {
        if (e.target !== cell) return;
        const idx = state.colOrder.indexOf(key);
        if (e.altKey && e.shiftKey && e.key === "ArrowLeft") {
          e.preventDefault();
          if (idx > 0) moveDiffColumn(key, idx - 1, true);
        } else if (e.altKey && e.shiftKey && e.key === "ArrowRight") {
          e.preventDefault();
          if (idx < state.colOrder.length - 1) moveDiffColumn(key, idx + 2, true);
        } else if (e.altKey && !e.shiftKey && !e.ctrlKey && e.key === "ArrowLeft") {
          e.preventDefault();
          setDiffColumnWidth(key, cell.getBoundingClientRect().width - 16, true);
        } else if (e.altKey && !e.shiftKey && !e.ctrlKey && e.key === "ArrowRight") {
          e.preventDefault();
          setDiffColumnWidth(key, cell.getBoundingClientRect().width + 16, true);
        } else if (e.altKey && !e.shiftKey && !e.ctrlKey && e.key === "0") {
          e.preventDefault();
          resetDiffColumnWidth(key);
        } else if ((e.shiftKey && e.key === "F10") || e.key === "ContextMenu") {
          e.preventDefault();
          openColumnMenu(key);
        }
      });

      cell.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        if (e.target instanceof Element && e.target.closest(".diff-col-resizer")) return;
        const startX = e.clientX;
        let line = null;
        let targetIdx = null;
        const fromIdx = state.colOrder.indexOf(key);

        const move = (ev) => {
          if (!line) {
            if (Math.abs(ev.clientX - startX) < 5) return;
            line = el("div", "diff-col-drop-line");
            cell.classList.add("is-dragging");
            document.body.classList.add("col-moving");
          }
          const headers = Array.from(header.querySelectorAll(".diff-col-header"));
          const rects = headers.map((h) => h.getBoundingClientRect());
          targetIdx = rects.filter((r) => ev.clientX > r.left + r.width / 2).length;
          if (targetIdx === fromIdx || targetIdx === fromIdx + 1) {
            targetIdx = null;
            line.remove();
            return;
          }
          const scroller = document.getElementById("diff-scroll-wrap");
          const wrapRect = scroller ? scroller.getBoundingClientRect() : header.getBoundingClientRect();
          const x =
            targetIdx < rects.length ? rects[targetIdx].left : rects[rects.length - 1].right;
          line.style.left = `${Math.max(wrapRect.left, Math.min(wrapRect.right - 2, x - 1))}px`;
          line.style.top = `${wrapRect.top}px`;
          line.style.height = `${wrapRect.height}px`;
          if (!line.isConnected) document.body.appendChild(line);
        };

        const done = (ev) => {
          cell.removeEventListener("pointermove", move);
          cell.removeEventListener("pointerup", done);
          cell.removeEventListener("pointercancel", done);
          window.removeEventListener("keydown", esc, true);
          cell.classList.remove("is-dragging");
          document.body.classList.remove("col-moving");
          if (line) line.remove();
          if (ev.type === "pointerup" && targetIdx !== null) {
            moveDiffColumn(key, targetIdx, false);
          }
        };

        const esc = (ev) => {
          if (ev.key === "Escape") {
            ev.preventDefault();
            done(ev);
          }
        };

        try {
          cell.setPointerCapture(e.pointerId);
        } catch (_err) {
          // Ignore if pointer capture is unavailable in headless environments.
        }
        cell.addEventListener("pointermove", move);
        cell.addEventListener("pointerup", done);
        cell.addEventListener("pointercancel", done);
        window.addEventListener("keydown", esc, true);
      });

      const grip = el("span", "diff-col-resizer");
      grip.setAttribute("role", "separator");
      grip.setAttribute("aria-orientation", "vertical");
      grip.setAttribute(
        "aria-label",
        tr("caelrename.table.col_resize_aria", "Resize {column} column", { column: label }),
      );
      grip.setAttribute("tabindex", "0");
      grip.title = tr(
        "caelrename.table.col_resize_hint",
        "Drag to resize column. Double-click to reset width.",
      );

      grip.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        e.preventDefault();
        const startX = e.clientX;
        const startW = cell.getBoundingClientRect().width;
        let moved = false;

        const move = (ev) => {
          if (!moved && Math.abs(ev.clientX - startX) < 2) return;
          moved = true;
          setDiffColumnWidth(key, startW + (ev.clientX - startX), false);
        };

        const done = () => {
          grip.removeEventListener("pointermove", move);
          grip.removeEventListener("pointerup", done);
          grip.removeEventListener("pointercancel", done);
          grip.classList.remove("is-resizing");
          document.body.classList.remove("col-resizing");
          if (moved) persistColumnWidths();
        };

        try {
          grip.setPointerCapture(e.pointerId);
        } catch (_err) {
          // Ignore if pointer capture is unavailable in headless environments.
        }
        grip.classList.add("is-resizing");
        document.body.classList.add("col-resizing");
        grip.addEventListener("pointermove", move);
        grip.addEventListener("pointerup", done);
        grip.addEventListener("pointercancel", done);
      });

      grip.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        resetDiffColumnWidth(key);
      });

      grip.addEventListener("keydown", (e) => {
        const step = e.shiftKey ? 48 : 16;
        if (e.key === "ArrowLeft") {
          e.preventDefault();
          e.stopPropagation();
          setDiffColumnWidth(key, cell.getBoundingClientRect().width - step, true);
        } else if (e.key === "ArrowRight") {
          e.preventDefault();
          e.stopPropagation();
          setDiffColumnWidth(key, cell.getBoundingClientRect().width + step, true);
        } else if (e.key === "Home" || e.key === "0") {
          e.preventDefault();
          e.stopPropagation();
          resetDiffColumnWidth(key);
        }
      });

      cell.appendChild(grip);
      header.appendChild(cell);
    }
  }

  function buildDiffCell(colKey, row) {
    if (colKey === "state") {
      const stateCell = el("div", "diff-cell col-state");
      const [sym, label] = statusBadgeMeta(row.status);
      stateCell.appendChild(el("span", `status-badge ${row.status}`, `${sym} ${label}`));
      return stateCell;
    }
    if (colKey === "before") {
      const beforeCell = el("div", "diff-cell col-before");
      if (row.rel_dir) {
        beforeCell.appendChild(el("span", "diff-dir-prefix", `${row.rel_dir}/`));
      }
      beforeCell.appendChild(document.createTextNode(row.old_name));
      if (row.has_bidi) {
        beforeCell.appendChild(el("span", "bidi-badge", "BiDi"));
      }
      beforeCell.title = row.rel_dir ? `${row.rel_dir}/${row.old_name}` : row.old_name;
      return beforeCell;
    }
    if (colKey === "after") {
      const afterCell = el(
        "div",
        row.status === "error"
          ? "diff-cell col-after errored"
          : row.status === "cycle" || row.status === "case_only"
            ? "diff-cell col-after special"
            : row.status === "planned"
              ? "diff-cell col-after changed"
              : "diff-cell col-after",
      );
      afterCell.textContent = row.new_name;
      afterCell.title = row.new_name;
      return afterCell;
    }
    const notesCell = el("div", "diff-cell col-notes");
    if (Array.isArray(row.issues) && row.issues.length > 0) {
      const msg = row.issues.map((iss) => iss.message).join(" · ");
      notesCell.textContent = msg;
      notesCell.title = msg;
    } else if (row.via_staging) {
      notesCell.textContent = tr("caelrename.table.via_staging", "Two-phase safe staging");
    }
    return notesCell;
  }

  function renderVirtualRows() {
    const scroller = document.getElementById("diff-scroll-wrap");
    const spacer = document.getElementById("diff-spacer");
    const viewport = document.getElementById("diff-viewport");
    if (!scroller || !spacer || !viewport) return;

    const total = state.totalFiltered;
    spacer.style.height = `${Math.max(ROW_HEIGHT, total * ROW_HEIGHT)}px`;

    if (total === 0) {
      viewport.style.transform = "translateY(0px)";
      viewport.textContent = "";
      const hasFilter =
        Boolean(state.filterText && state.filterText.trim()) || state.filterStatus !== "all";
      let msg;
      if (hasFilter) {
        msg = tr("caelrename.table.empty_filter", "No items match the current filter.");
      } else if (
        state.hiddenSubdirCount > 0 &&
        !state.config.recursive &&
        !state.config.include_folders
      ) {
        msg = tr(
          "caelrename.table.empty_subfolders_only",
          "No direct files here ({count} subfolders hidden). Enable Subfolders or Folders above to include them.",
          { count: state.hiddenSubdirCount },
        );
      } else {
        msg = tr("caelrename.table.empty_folder", "This folder is empty.");
      }
      viewport.appendChild(el("div", "diff-empty-msg", msg));
      return;
    }

    const scrollTop = scroller.scrollTop;
    const viewHeight = Math.max(100, (scroller.clientHeight || 500) - HEADER_HEIGHT);
    const firstVisible = Math.floor(scrollTop / ROW_HEIGHT);
    const visibleCount = Math.ceil(viewHeight / ROW_HEIGHT);
    const startIdx = Math.max(0, firstVisible - OVERSCAN);
    const endIdx = Math.min(total, firstVisible + visibleCount + OVERSCAN);

    const cacheEnd = state.rowCacheOffset + state.rowCache.length;
    if (startIdx < state.rowCacheOffset || endIdx > cacheEnd) {
      const fetchOffset = Math.max(0, startIdx - 40);
      sendPreviewQuery(fetchOffset);
    }

    viewport.style.transform = `translateY(${startIdx * ROW_HEIGHT}px)`;
    const frag = document.createDocumentFragment();
    for (let i = startIdx; i < endIdx; i += 1) {
      const localIdx = i - state.rowCacheOffset;
      const row = state.rowCache[localIdx];
      if (!row) continue;

      const rowEl = el(
        "div",
        `diff-grid-row diff-row status-${row.status}${i % 2 === 1 ? " is-alt" : ""}`,
      );
      rowEl.setAttribute("role", "row");

      for (const colKey of state.colOrder) {
        rowEl.appendChild(buildDiffCell(colKey, row));
      }
      frag.appendChild(rowEl);
    }
    viewport.textContent = "";
    viewport.appendChild(frag);
  }

  function renderStatusBar() {
    const bar = document.getElementById("status-bar");
    if (!bar || !UI || typeof UI.renderStandardStatusBar !== "function") return;
    const metricsText =
      state.config.show_ram_metrics && state.lastRamBytes !== null
        ? tr("caelrename.status.ram_metrics", "RAM: {size}", {
            size: formatBytes(state.lastRamBytes),
          })
        : "";
    const rightItems = [];
    if (state.folderLoaded && state.summary) {
      rightItems.push({
        text: `${state.summary.changed_count} / ${state.summary.total_entries}`,
        mono: true,
      });
    }
    rightItems.push({
      text: `${state.journal.length} undo`,
      mono: true,
      sepBefore: rightItems.length > 0,
    });
    UI.renderStandardStatusBar(bar, {
      showMetrics: state.config.show_ram_metrics,
      metricsText,
      leftItems: [{ text: tr("common.status.ready", "Ready") }],
      rightItems,
    });
  }

  function openHistoryModal() {
    const modal = document.getElementById("history-modal");
    if (!modal || !UI) return;
    modal.textContent = "";
    const card = el("div", "cael-modal-card history-card");

    const head = el("div", "modal-header-row");
    const title = el("h2", "", tr("caelrename.history.title", "Undo History"));
    title.id = "history-modal-title";
    const closeBtn = el("button", "tb-btn", "✕");
    closeBtn.type = "button";
    closeBtn.setAttribute("aria-label", "Close history dialog");
    closeBtn.addEventListener("click", () => closeHistoryModal());
    head.appendChild(title);
    head.appendChild(closeBtn);
    card.appendChild(head);

    const list = el("div", "history-list");
    if (state.journal.length === 0) {
      list.appendChild(el("div", "diff-empty-msg", tr("caelrename.history.empty", "No applied rename batches recorded yet.")));
    } else {
      state.journal.forEach((tx) => {
        const item = el("div", "history-item");
        const meta = el("div", "history-meta");
        const rootEl = el("div", "history-root cael-ltr-isolate", tx.display_root);
        rootEl.dir = "ltr";
        meta.appendChild(rootEl);
        meta.appendChild(
          el(
            "div",
            "history-sub",
            `${formatEpoch(tx.timestamp_epoch)} · ${tr("caelrename.count.items", "{count} items", { count: tx.item_count })}`,
          ),
        );
        const undoBtn = el("button", "about-btn", tr("caelrename.action.undo", "Undo"));
        undoBtn.type = "button";
        undoBtn.addEventListener("click", () => {
          closeHistoryModal();
          postIpc("undo_tx", { tx_id: tx.tx_id });
        });
        item.appendChild(meta);
        item.appendChild(undoBtn);
        list.appendChild(item);
      });
    }
    card.appendChild(list);

    const foot = el("div", "modal-footer-row");
    const clearBtn = el(
      "button",
      "about-btn cael-btn-danger",
      tr("caelrename.action.clear_history", "Clear History…"),
    );
    clearBtn.type = "button";
    clearBtn.disabled = state.journal.length === 0;
    clearBtn.addEventListener("click", () => {
      closeHistoryModal();
      postIpc("request_clear_journal");
    });
    const doneBtn = el("button", "about-btn", "Close");
    doneBtn.type = "button";
    doneBtn.addEventListener("click", () => closeHistoryModal());
    foot.appendChild(clearBtn);
    foot.appendChild(doneBtn);
    card.appendChild(foot);

    modal.appendChild(card);
    modal.onclick = (e) => {
      if (e.target === modal) closeHistoryModal();
    };
    modal.classList.remove("hidden");
    UI.activateModal(modal, "#history-modal button");
  }

  function closeHistoryModal() {
    const modal = document.getElementById("history-modal");
    if (!modal || modal.classList.contains("hidden")) return;
    modal.classList.add("hidden");
    modal.textContent = "";
    UI.deactivateModal(modal, true);
  }

  function openSavePresetModal() {
    const modal = document.getElementById("preset-save-modal");
    if (!modal || !UI) return;
    modal.textContent = "";
    const card = el("div", "cael-modal-card");
    const head = el("div", "modal-header-row");
    const title = el("h2", "", tr("caelrename.presets.save_title", "Save Preset"));
    title.id = "preset-save-title";
    const closeBtn = el("button", "tb-btn", "✕");
    closeBtn.type = "button";
    closeBtn.setAttribute("aria-label", "Close save preset dialog");
    closeBtn.addEventListener("click", () => closeSavePresetModal());
    head.appendChild(title);
    head.appendChild(closeBtn);
    card.appendChild(head);

    const form = el("form", "preset-form");
    const nameLbl = el("label", "", tr("caelrename.presets.name_label", "Preset Name"));
    nameLbl.htmlFor = "preset-name-input";
    const nameInput = document.createElement("input");
    nameInput.id = "preset-name-input";
    nameInput.type = "text";
    nameInput.maxLength = 64;
    nameInput.required = true;
    const descLbl = el("label", "", tr("caelrename.presets.desc_label", "Description (optional)"));
    descLbl.htmlFor = "preset-desc-input";
    const descInput = document.createElement("input");
    descInput.id = "preset-desc-input";
    descInput.type = "text";
    descInput.maxLength = 240;

    const foot = el("div", "modal-footer-row");
    const cancelBtn = el("button", "about-btn", tr("common.dialog.cancel", "Cancel"));
    cancelBtn.type = "button";
    cancelBtn.addEventListener("click", () => closeSavePresetModal());
    const saveBtn = el("button", "about-btn about-btn-primary", tr("common.dialog.save", "Save"));
    saveBtn.type = "submit";
    foot.appendChild(cancelBtn);
    foot.appendChild(saveBtn);

    form.appendChild(nameLbl);
    form.appendChild(nameInput);
    form.appendChild(descLbl);
    form.appendChild(descInput);
    form.appendChild(foot);
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      const name = nameInput.value.trim();
      if (!name) return;
      postIpc("save_preset", {
        name,
        description: descInput.value.trim(),
        rules: state.rules,
      });
      closeSavePresetModal();
    });

    card.appendChild(form);
    modal.appendChild(card);
    modal.onclick = (e) => {
      if (e.target === modal) closeSavePresetModal();
    };
    modal.classList.remove("hidden");
    UI.activateModal(modal, "#preset-name-input");
  }

  function closeSavePresetModal() {
    const modal = document.getElementById("preset-save-modal");
    if (!modal || modal.classList.contains("hidden")) return;
    modal.classList.add("hidden");
    modal.textContent = "";
    UI.deactivateModal(modal, true);
  }

  function openPreferences(activeTab, preserveFocus) {
    if (!UI) return;
    const i18nPayload =
      (I18n && typeof I18n.getPayload === "function" ? I18n.getPayload() : null) || boot.i18n || {};
    const categories = [
      {
        id: "appearance",
        label: tr("caelrename.prefs.appearance", "Appearance"),
        render: (panel) => {
          panel.textContent = "";
          panel.appendChild(
            el(
              "h3",
              "prefs-section-title",
              tr("caelrename.prefs.theme_contrast", "Theme & Contrast"),
            ),
          );

          const modeRow = el("div", "prefs-row");
          modeRow.appendChild(
            el("div", "prefs-row-label", tr("caelrename.prefs.theme_mode", "Theme Mode")),
          );
          const seg = el("div", "seg-group three");
          ["system", "light", "dark"].forEach((mode) => {
            const btn = el("button", "seg-btn", themeModeLabel(mode));
            btn.type = "button";
            if (state.config.theme_mode === mode) btn.classList.add("active", "cael-active");
            btn.addEventListener("click", () => {
              setThemeMode(mode);
              seg.querySelectorAll(".seg-btn").forEach((b) => {
                b.classList.toggle("active", b === btn);
                b.classList.toggle("cael-active", b === btn);
              });
            });
            seg.appendChild(btn);
          });
          modeRow.appendChild(seg);
          panel.appendChild(modeRow);

          const themeRow = el("div", "prefs-row");
          themeRow.appendChild(
            el("label", "prefs-row-label", tr("caelrename.prefs.color_theme", "Color Theme")),
          );
          const themeSel = document.createElement("select");
          themeSel.className = "pop-select";
          themeSel.id = "pref-color-theme";
          UI.orderThemes(state.themes).forEach((t) => {
            const opt = document.createElement("option");
            opt.value = t.id;
            const label = UI.themeDisplayName(t);
            opt.textContent = t.is_user
              ? tr("caelrename.prefs.theme_custom_suffix", "{name} (Custom)", { name: label })
              : label;
            themeSel.appendChild(opt);
          });
          themeSel.value = state.config.color_theme || "default";
          themeSel.addEventListener("change", () => {
            postIpc("set_pref", { key: "color_theme", value: themeSel.value });
          });
          themeRow.appendChild(themeSel);
          panel.appendChild(themeRow);

          state.activeAccentPrefsApi = UI.buildAccentPrefsSection({
            accentLight: state.config.accent_light,
            accentDark: state.config.accent_dark,
            effectiveTheme: state.effectiveTheme,
            onChange: (mode, value) => {
              const key = mode === "dark" ? "accent_dark" : "accent_light";
              state.config[key] = value;
              postIpc("set_pref", { key, value });
            },
          });
          panel.appendChild(state.activeAccentPrefsApi.element);

          const makeCheck = (id, key, label, desc) => {
            const row = el("div", "prefs-row");
            const lbl = el("label", "pop-check");
            const cb = document.createElement("input");
            cb.id = id;
            cb.type = "checkbox";
            cb.checked = Boolean(state.config[key]);
            cb.addEventListener("change", () => {
              postIpc("set_pref", { key, value: cb.checked });
            });
            lbl.appendChild(cb);
            lbl.appendChild(el("span", "", label));
            row.appendChild(lbl);
            if (desc) row.appendChild(el("div", "prefs-desc", desc));
            return row;
          };

          panel.appendChild(
            makeCheck(
              "pref-boost-contrast",
              "boost_contrast",
              tr("caelrename.prefs.boost_contrast", "Boost UI Contrast"),
              tr(
                "caelrename.prefs.boost_contrast_desc",
                "Stronger borders and WCAG 2.1 AA accent highlights.",
              ),
            ),
          );
          panel.appendChild(
            makeCheck(
              "pref-backdrop-blur",
              "backdrop_blur",
              tr("caelrename.prefs.backdrop_blur", "Modal Backdrop Blur"),
              tr(
                "caelrename.prefs.backdrop_blur_desc",
                "Blur background behind dialogs (uses extra GPU/CPU).",
              ),
            ),
          );
          if (boot.is_windows) {
            panel.appendChild(
              makeCheck(
                "pref-match-titlebar",
                "match_titlebar_color",
                tr("caelrename.prefs.match_titlebar", "Match Titlebar Color"),
                tr(
                  "caelrename.prefs.match_titlebar_desc",
                  "Tint the Windows caption bar to match the active theme.",
                ),
              ),
            );
            panel.appendChild(
              makeCheck(
                "pref-mica",
                "mica_backdrop",
                tr("caelrename.prefs.mica_backdrop", "Mica Window Backdrop"),
                tr(
                  "caelrename.prefs.mica_backdrop_desc",
                  "Enable Windows 11 translucent Mica backdrop.",
                ),
              ),
            );
          }

          state.activeThemeActionsApi = UI.buildThemeActionsSection({
            deferReloadStatus: true,
            warnings: state.themeWarnings,
            showCustomCss: true,
            customCssLabel: tr("caelrename.prefs.open_custom_css", "Open custom.css"),
            onOpenFolder: () => postIpc("open_themes_dir"),
            onOpenCustomCss: () => postIpc("open_custom_css"),
            onExportCurrent: () => postIpc("export_theme"),
            onReload: () => postIpc("reload_themes"),
          });
          panel.appendChild(state.activeThemeActionsApi.element);

          if (!state.systemFonts && !state.loadingSystemFonts) {
            state.loadingSystemFonts = true;
            postIpc("list_fonts", {});
          }
          state.activeFontPrefsApi = UI.buildFontPrefsSection({
            uiFont: state.config.ui_font,
            monoFont: state.config.mono_font,
            systemFonts: state.systemFonts,
            userFonts: state.userFonts,
            loadingSystemFonts: state.loadingSystemFonts,
            onUiFontChange: (value) => postIpc("set_pref", { key: "ui_font", value }),
            onMonoFontChange: (value) => postIpc("set_pref", { key: "mono_font", value }),
            onOpenFontsFolder: () => postIpc("open_fonts_folder", {}),
            onReloadFonts: () => postIpc("reload_fonts", {}),
          });
          panel.appendChild(state.activeFontPrefsApi.element);
        },
      },
      UI.buildLanguagePrefsCategory({
        configLanguage: i18nPayload.config_language,
        activeLocale: i18nPayload.active_locale,
        systemLocale: i18nPayload.system_locale,
        availableLocales: i18nPayload.available_locales,
        localesDirDisplay: i18nPayload.locales_dir_display,
        sharedLocalesDirDisplay: i18nPayload.shared_locales_dir_display,
        loadWarnings: i18nPayload.load_warnings,
        onChange: (language) => postIpc("set_language", { language }),
        onReload: () => postIpc("reload_locales"),
        onOpenFolder: () => postIpc("open_locales_folder"),
        onExportTemplate: () => postIpc("export_locale_template", { mode: "english" }),
        onExportCurrent: () => postIpc("export_locale_template", { mode: "current" }),
      }),
      {
        id: "behavior",
        label: tr("caelrename.prefs.behavior", "Behavior"),
        render: (panel) => {
          panel.textContent = "";
          panel.appendChild(
            el(
              "h3",
              "prefs-section-title",
              tr("caelrename.prefs.behavior_section", "Undo History"),
            ),
          );
          const row = el("div", "prefs-row");
          const lbl = el(
            "label",
            "prefs-row-label",
            tr("caelrename.prefs.max_journal", "Undo History Limit"),
          );
          lbl.htmlFor = "pref-max-journal";
          row.appendChild(lbl);
          const input = document.createElement("input");
          input.id = "pref-max-journal";
          input.className = "pop-select";
          input.type = "number";
          input.min = "1";
          input.max = "200";
          input.value = String(state.config.max_journal_entries || 50);
          input.addEventListener("change", () => {
            const n = Math.max(1, Math.min(200, Number.parseInt(input.value, 10) || 50));
            input.value = String(n);
            postIpc("set_pref", { key: "max_journal_entries", value: n });
          });
          row.appendChild(input);
          panel.appendChild(row);
        },
      },
      {
        id: "performance",
        label: tr("caelrename.prefs.performance", "Performance"),
        render: (panel) => {
          panel.textContent = "";
          panel.appendChild(
            el(
              "h3",
              "prefs-section-title",
              tr("caelrename.prefs.diagnostics_rendering", "Diagnostics & Rendering"),
            ),
          );
          const ramRow = el("div", "prefs-row");
          const ramLbl = el("label", "pop-check");
          const ramCb = document.createElement("input");
          ramCb.id = "pref-show-ram";
          ramCb.type = "checkbox";
          ramCb.checked = Boolean(state.config.show_ram_metrics);
          ramCb.addEventListener("change", () => {
            state.config.show_ram_metrics = ramCb.checked;
            postIpc("set_pref", { key: "show_ram_metrics", value: ramCb.checked });
            syncRamTimer();
          });
          ramLbl.appendChild(ramCb);
          ramLbl.appendChild(
            el(
              "span",
              "",
              tr("caelrename.prefs.show_ram_metrics", "Show memory metrics in status bar"),
            ),
          );
          ramRow.appendChild(ramLbl);
          ramRow.appendChild(
            el(
              "div",
              "prefs-desc",
              tr(
                "caelrename.prefs.show_ram_metrics_desc",
                "Off by default; zero polling occurs when disabled.",
              ),
            ),
          );
          panel.appendChild(ramRow);

          const gpuRow = el("div", "prefs-row");
          const gpuLbl = el("label", "pop-check");
          const gpuCb = document.createElement("input");
          gpuCb.id = "pref-gpu-accel";
          gpuCb.type = "checkbox";
          gpuCb.checked = Boolean(state.config.gpu_acceleration);
          gpuCb.addEventListener("change", () => {
            postIpc("set_pref", { key: "gpu_acceleration", value: gpuCb.checked });
          });
          gpuLbl.appendChild(gpuCb);
          gpuLbl.appendChild(
            el(
              "span",
              "",
              tr("caelrename.prefs.gpu_acceleration", "GPU Acceleration (restart required)"),
            ),
          );
          gpuRow.appendChild(gpuLbl);
          panel.appendChild(gpuRow);
        },
      },
    ];

    UI.openPrefsModal({
      title: tr("common.prefs.title", "Preferences"),
      activeTab: typeof activeTab === "string" ? activeTab : undefined,
      preserveFocus: typeof preserveFocus === "boolean" ? preserveFocus : false,
      categories,
      onClose: () => {
        state.activeFontPrefsApi = null;
        state.activeThemeActionsApi = null;
        state.activeAccentPrefsApi = null;
      },
    });
  }

  function openAbout() {
    if (!UI || typeof UI.openAboutModal !== "function") return;
    UI.openAboutModal({
      name: boot.app_name || "CaelRename",
      version: boot.version || "0.1.0",
      description: tr("caelrename.app.description", boot.description || ""),
      repoUrl: boot.repo_url,
      licenseUrl: boot.license_url,
      iconUrl: "/icon-128.png",
      onOpenUrl: (url) => postIpc("open_external", { url }),
      onCheckUpdates: () => postIpc("check_updates"),
    });
  }

  function openPalette() {
    if (!UI || typeof UI.openCommandPalette !== "function") return;
    const cmdBadge = tr("common.palette.badge_cmd", "Cmd");
    const themeBadge = tr("caelrename.palette.badge_theme", "Theme");
    const provider = {
      placeholder: tr(
        "caelrename.palette.placeholder",
        "Type to search commands or themes…",
      ),
      hints: [
        { prefix: ">", label: tr("common.palette.hint_commands", "commands") },
        { prefix: "@", label: tr("common.palette.hint_themes", "themes") },
      ],
      getItems: (_query, _mode) => {
        const items = [
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.open_folder", "Open Folder…"),
            sub: "Ctrl+O",
            run: () => postIpc("choose_folder"),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.rescan", "Rescan Folder"),
            sub: "Ctrl+R",
            run: () => triggerRescan(),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.apply", "Apply Rename…"),
            sub: "",
            run: () => postIpc("request_apply", { plan_gen: state.planGen }),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.undo", "Undo Last Batch…"),
            sub: "",
            run: () => postIpc("undo_latest"),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.history", "Undo History…"),
            sub: "",
            run: () => openHistoryModal(),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.palette.cmd_filter", "Focus Filter"),
            sub: "Ctrl+F",
            run: () => document.getElementById("filter-text")?.focus(),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.zoom_in", "Zoom In"),
            sub: "Ctrl+=",
            run: () => setZoom(state.config.zoom_percent + 10),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.zoom_out", "Zoom Out"),
            sub: "Ctrl+-",
            run: () => setZoom(state.config.zoom_percent - 10),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.reset_zoom", "Reset Zoom"),
            sub: "Ctrl+0",
            run: () => setZoom(100),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.reset_columns", "Reset Columns"),
            sub: "",
            run: () => resetAllDiffColumns(),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.always_on_top", "Always on Top"),
            sub: "Ctrl+Shift+P",
            run: () => postIpc("toggle_always_on_top"),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.palette.cmd_fullscreen", "Toggle Fullscreen"),
            sub: "F11",
            run: () => postIpc("toggle_fullscreen"),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.menu.preferences", "Preferences…"),
            sub: "Ctrl+,",
            run: () => openPreferences(),
          },
          {
            badge: cmdBadge,
            mode: "commands",
            title: tr("caelrename.palette.cmd_about", "About CaelRename"),
            sub: "",
            run: () => openAbout(),
          },
        ];
        UI.orderThemes(state.themes).forEach((t) => {
          items.push({
            badge: themeBadge,
            mode: "themes",
            title: UI.themeDisplayName(t),
            sub: t.is_user
              ? tr("caelrename.palette.theme_custom", "Custom theme")
              : tr("caelrename.palette.theme_builtin", "Built-in"),
            run: () => postIpc("set_pref", { key: "color_theme", value: t.id }),
          });
        });
        return items;
      },
    };
    UI.openCommandPalette(provider);
  }

  function buildMenuItems(kind) {
    if (kind === "file") {
      const items = [
        {
          label: tr("caelrename.menu.open_folder", "Open Folder…"),
          shortcut: "Ctrl+O",
          shortcutAria: "Control+O",
          onClick: () => postIpc("choose_folder"),
        },
        {
          label: tr("caelrename.menu.rescan", "Rescan Folder"),
          shortcut: "Ctrl+R",
          shortcutAria: "Control+R",
          disabled: !state.folderLoaded,
          onClick: () => triggerRescan(),
        },
        { type: "divider" },
        { type: "section", label: tr("caelrename.menu.recent_folders", "Recent Folders") },
      ];
      if (state.recent.length > 0) {
        state.recent.forEach((entry) => {
          items.push({
            label: entry.display,
            title: entry.display,
            onClick: () => postIpc("open_folder", { path: entry.path }),
          });
        });
      } else {
        items.push({
          label: tr("caelrename.menu.no_recent_folders", "No recent folders"),
          disabled: true,
        });
      }
      items.push(
        {
          label: tr("caelrename.menu.clear_recent", "Clear Recent Folders"),
          disabled: state.recent.length === 0,
          onClick: () => postIpc("clear_recent"),
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.preferences", "Preferences…"),
          shortcut: "Ctrl+,",
          shortcutAria: "Control+,",
          onClick: () => openPreferences(),
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.exit", "Exit"),
          shortcut: "Alt+F4",
          onClick: () => postIpc("exit"),
        },
      );
      return items;
    }

    if (kind === "edit") {
      return [
        {
          label: tr("caelrename.menu.apply", "Apply Rename…"),
          disabled: !state.summary || !state.summary.can_apply,
          onClick: () => postIpc("request_apply", { plan_gen: state.planGen }),
        },
        {
          label: tr("caelrename.menu.undo", "Undo Last Batch…"),
          disabled: state.journal.length === 0,
          onClick: () => postIpc("undo_latest"),
        },
        {
          label: tr("caelrename.menu.history", "Undo History…"),
          onClick: () => openHistoryModal(),
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.clear_rules", "Clear Rules"),
          disabled: state.rules.length === 0,
          onClick: () => {
            state.rules = [];
            renderRules();
            scheduleRulesUpdate();
          },
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.filter_ellipsis", "Filter…"),
          shortcut: "Ctrl+F",
          shortcutAria: "Control+F",
          onClick: () => document.getElementById("filter-text")?.focus(),
        },
      ];
    }

    if (kind === "view") {
      const mode = String(state.config.theme_mode || "system");
      return [
        {
          label: tr("caelrename.menu.command_palette", "Command Palette…"),
          shortcut: "Ctrl+K",
          shortcutAria: "Control+K",
          onClick: () => openPalette(),
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.zoom_in", "Zoom In"),
          shortcut: "Ctrl+=",
          shortcutAria: "Control+=",
          onClick: () => setZoom(state.config.zoom_percent + 10),
        },
        {
          label: tr("caelrename.menu.zoom_out", "Zoom Out"),
          shortcut: "Ctrl+-",
          shortcutAria: "Control+-",
          onClick: () => setZoom(state.config.zoom_percent - 10),
        },
        {
          label: tr("caelrename.menu.reset_zoom", "Reset Zoom"),
          shortcut: "Ctrl+0",
          shortcutAria: "Control+0",
          onClick: () => setZoom(100),
        },
        {
          label: tr("caelrename.menu.reset_columns", "Reset Columns"),
          disabled: isDefaultColumnLayout(),
          onClick: () => resetAllDiffColumns(),
        },
        { type: "divider" },
        { type: "section", label: tr("caelrename.menu.theme_mode", "Theme Mode") },
        {
          label: tr("caelrename.menu.theme_system", "System"),
          role: "menuitemradio",
          checked: mode === "system",
          onClick: () => setThemeMode("system"),
        },
        {
          label: tr("caelrename.menu.theme_light", "Light"),
          role: "menuitemradio",
          checked: mode === "light",
          onClick: () => setThemeMode("light"),
        },
        {
          label: tr("caelrename.menu.theme_dark", "Dark"),
          role: "menuitemradio",
          checked: mode === "dark",
          onClick: () => setThemeMode("dark"),
        },
        { type: "divider" },
        {
          label: tr("caelrename.menu.always_on_top", "Always on Top"),
          role: "menuitemcheckbox",
          checked: Boolean(state.config.always_on_top),
          shortcut: "Ctrl+Shift+P",
          onClick: () => postIpc("toggle_always_on_top"),
        },
        {
          label: tr("caelrename.menu.show_memory_metrics", "Show Memory Metrics"),
          role: "menuitemcheckbox",
          checked: Boolean(state.config.show_ram_metrics),
          onClick: () => {
            const next = !state.config.show_ram_metrics;
            state.config.show_ram_metrics = next;
            postIpc("set_pref", { key: "show_ram_metrics", value: next });
            syncRamTimer();
          },
        },
      ];
    }

    return [];
  }

  function openMenu(kind, anchorId, focusFirst = true) {
    const labels = {
      file: tr("caelrename.menu.file_aria", "File menu"),
      edit: tr("caelrename.menu.edit_aria", "Edit menu"),
      view: tr("caelrename.menu.view_aria", "View menu"),
    };
    UI.openMenuPopover({
      kind,
      anchorId,
      ariaLabel: labels[kind] || tr("caelrename.menu.file_aria", "File menu"),
      focusFirst,
      items: buildMenuItems(kind),
    });
  }

  function renderToolbar() {
    const tb = document.getElementById("toolbar");
    if (!tb || !UI || typeof UI.renderStandardToolbar !== "function") return;

    UI.renderStandardToolbar(tb, {
      menus: [
        {
          id: "file",
          kind: "file",
          label: tr("caelrename.menu.file", "File"),
          title: tr("caelrename.menu.file_aria", "File menu"),
        },
        {
          id: "edit",
          kind: "edit",
          label: tr("caelrename.menu.edit", "Edit"),
          title: tr("caelrename.menu.edit_aria", "Edit menu"),
        },
        {
          id: "view",
          kind: "view",
          label: tr("caelrename.menu.view", "View"),
          title: tr("caelrename.menu.view_aria", "View menu"),
        },
      ],
      onOpenMenu: openMenu,
      onCommands: () => openPalette(),
      onAbout: () => openAbout(),
      quickActions: [],
      zoom: {
        percent: clampZoom(state.config.zoom_percent),
        onOut: () => setZoom(state.config.zoom_percent - 10),
        onReset: () => setZoom(100),
        onIn: () => setZoom(state.config.zoom_percent + 10),
      },
      theme: {
        mode: String(state.config.theme_mode || "system"),
        onCycle: () => cycleThemeMode(),
      },
      pin: {
        active: Boolean(state.config.always_on_top),
        onToggle: () => postIpc("toggle_always_on_top"),
      },
    });
  }

  function wireResizer() {
    const resizer = document.getElementById("sidebar-resizer");
    const ws = document.getElementById("workspace");
    if (!resizer || !ws) return;

    const applyWidth = (w, persist) => {
      const clamped = Math.max(220, Math.min(560, Math.round(w)));
      state.config.sidebar_width = clamped;
      ws.style.setProperty("--sidebar-width", `${clamped}px`);
      resizer.setAttribute("aria-valuenow", String(clamped));
      if (persist) postIpc("set_pref", { key: "sidebar_width", value: clamped });
    };

    resizer.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      const startX = e.clientX;
      const startW = state.config.sidebar_width || 340;
      const isRtl = document.documentElement.dir === "rtl";
      const onMove = (ev) => {
        const dx = isRtl ? startX - ev.clientX : ev.clientX - startX;
        applyWidth(startW + dx, false);
      };
      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        applyWidth(state.config.sidebar_width, true);
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    });

    resizer.addEventListener("keydown", (e) => {
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        applyWidth((state.config.sidebar_width || 340) - 16, true);
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        applyWidth((state.config.sidebar_width || 340) + 16, true);
      }
    });
  }

  function wireControls() {
    const kindSel = document.getElementById("add-rule-kind");
    if (kindSel) {
      RULE_KINDS.forEach((r) => {
        const opt = el("option", "", r.label);
        opt.value = r.kind;
        kindSel.appendChild(opt);
      });
    }

    document.getElementById("btn-add-rule")?.addEventListener("click", () => {
      addRule(kindSel ? kindSel.value : "find_replace");
    });
    document.getElementById("btn-rules-clear")?.addEventListener("click", () => {
      state.rules = [];
      renderRules();
      scheduleRulesUpdate();
    });
    document.getElementById("btn-empty-open")?.addEventListener("click", () => postIpc("choose_folder"));
    document.getElementById("btn-clear-recent")?.addEventListener("click", () => postIpc("clear_recent"));

    const presetSel = document.getElementById("preset-select");
    presetSel?.addEventListener("change", () => updatePresetDeleteState());
    document.getElementById("btn-preset-load")?.addEventListener("click", () => {
      const p = state.presets.find((item) => item.id === (presetSel ? presetSel.value : ""));
      if (!p) return;
      state.rules = JSON.parse(JSON.stringify(p.rules));
      renderRules();
      scheduleRulesUpdate();
    });
    document.getElementById("btn-preset-save")?.addEventListener("click", () => openSavePresetModal());
    document.getElementById("btn-preset-delete")?.addEventListener("click", () => {
      if (presetSel && presetSel.value) postIpc("delete_preset", { id: presetSel.value });
    });

    const btnRescan = document.getElementById("btn-rescan");
    if (btnRescan) {
      btnRescan.disabled = !state.folderLoaded;
      btnRescan.addEventListener("click", () => triggerRescan());
    }

    const chkRec = document.getElementById("chk-recursive");
    const chkFld = document.getElementById("chk-include-folders");
    const chkHid = document.getElementById("chk-show-hidden");
    if (chkRec) {
      chkRec.checked = Boolean(state.config.recursive);
      chkRec.addEventListener("change", () => postIpc("set_pref", { key: "recursive", value: chkRec.checked }));
    }
    if (chkFld) {
      chkFld.checked = Boolean(state.config.include_folders);
      chkFld.addEventListener("change", () => postIpc("set_pref", { key: "include_folders", value: chkFld.checked }));
    }
    if (chkHid) {
      chkHid.checked = Boolean(state.config.show_hidden);
      chkHid.addEventListener("change", () => postIpc("set_pref", { key: "show_hidden", value: chkHid.checked }));
    }

    document.getElementById("btn-apply-rename")?.addEventListener("click", () => {
      postIpc("request_apply", { plan_gen: state.planGen });
    });
    document.getElementById("btn-undo-latest")?.addEventListener("click", () => postIpc("undo_latest"));
    document.getElementById("btn-history")?.addEventListener("click", () => openHistoryModal());

    const filterInput = document.getElementById("filter-text");
    filterInput?.addEventListener("input", () => {
      state.filterText = filterInput.value;
      if (state.filterDebounce) clearTimeout(state.filterDebounce);
      state.filterDebounce = setTimeout(() => {
        state.filterDebounce = 0;
        const scroller = document.getElementById("diff-scroll-wrap");
        if (scroller) scroller.scrollTop = 0;
        state.lastRequestedOffset = -1;
        sendPreviewQuery(0);
      }, 120);
    });

    const filterStatus = document.getElementById("filter-status");
    filterStatus?.addEventListener("change", () => {
      state.filterStatus = filterStatus.value;
      const scroller = document.getElementById("diff-scroll-wrap");
      if (scroller) scroller.scrollTop = 0;
      state.lastRequestedOffset = -1;
      sendPreviewQuery(0);
    });

    document.getElementById("diff-scroll-wrap")?.addEventListener("scroll", () => {
      if (state.scrollTimer) return;
      state.scrollTimer = window.requestAnimationFrame(() => {
        state.scrollTimer = 0;
        renderVirtualRows();
      });
    });

    if (UI && typeof UI.wireGlobalShortcuts === "function") {
      UI.wireGlobalShortcuts({
        onOpen: () => postIpc("choose_folder"),
        onReload: () => triggerRescan(),
        onPreferences: () => openPreferences(),
        onCommandPalette: () => openPalette(),
        onFind: () => document.getElementById("filter-text")?.focus(),
        onCycleTheme: () => cycleThemeMode(),
        onAlwaysOnTop: () => postIpc("toggle_always_on_top"),
        onFullscreen: () => postIpc("toggle_fullscreen"),
        onZoomIn: () => setZoom(state.config.zoom_percent + 10),
        onZoomOut: () => setZoom(state.config.zoom_percent - 10),
        onZoomReset: () => setZoom(100),
        onEscape: () => {
          if (UI.getActivePopover()) {
            UI.closeMenuPopover(true);
            return true;
          }
          const hm = document.getElementById("history-modal");
          if (hm && !hm.classList.contains("hidden")) {
            closeHistoryModal();
            return true;
          }
          const pm = document.getElementById("preset-save-modal");
          if (pm && !pm.classList.contains("hidden")) {
            closeSavePresetModal();
            return true;
          }
          return false;
        },
      });
    }
  }

  window.__caelReceive = (msg) => {
    if (!msg || typeof msg !== "object") return;
    switch (msg.type) {
      case "folder_loaded": {
        state.folderLoaded = true;
        state.planGen = msg.plan_gen;
        state.rootPath = msg.root_path;
        state.rootDisplay = msg.root_display;
        state.hiddenSubdirCount = Number(msg.hidden_subdir_count) || 0;
        state.skippedSymlinks = msg.skipped_symlinks;
        state.skippedErrors = msg.skipped_errors;
        state.truncated = msg.truncated;
        state.summary = msg.summary;
        state.totalFiltered = msg.total_filtered;
        state.rowCacheOffset = msg.offset;
        state.rowCache = msg.rows;
        state.lastRequestedOffset = -1;
        document.getElementById("empty-state")?.classList.add("hidden");
        document.getElementById("preview-view")?.classList.remove("hidden");
        const pathEl = document.getElementById("active-folder-path");
        if (pathEl) pathEl.textContent = msg.root_display;
        const rescanBtn = document.getElementById("btn-rescan");
        if (rescanBtn) rescanBtn.disabled = false;
        renderSummaryBar();
        renderVirtualRows();
        renderToolbar();
        renderStatusBar();
        break;
      }
      case "plan_updated": {
        state.planGen = msg.plan_gen;
        state.summary = msg.summary;
        state.totalFiltered = msg.total_filtered;
        state.rowCacheOffset = msg.offset;
        state.rowCache = msg.rows;
        state.lastRequestedOffset = -1;
        renderSummaryBar();
        renderVirtualRows();
        renderToolbar();
        renderStatusBar();
        break;
      }
      case "preview_slice": {
        if (msg.plan_gen !== state.planGen || msg.query_id !== state.queryId) return;
        state.totalFiltered = msg.total_filtered;
        state.rowCacheOffset = msg.offset;
        state.rowCache = msg.rows;
        state.lastRequestedOffset = -1;
        renderVirtualRows();
        break;
      }
      case "scan_error": {
        UI.openAppDialog({
          id: 0,
          level: "warning",
          title: msg.headline || "Scan Error",
          message: msg.detail || "Unable to open folder.",
          buttons: [{ id: "ok", label: tr("common.dialog.ok", "OK"), variant: "primary" }],
          cancel_id: "ok",
          default_focus_id: "ok",
        });
        break;
      }
      case "journal_updated": {
        state.journal = Array.isArray(msg.entries) ? msg.entries : [];
        renderSummaryBar();
        renderToolbar();
        renderStatusBar();
        break;
      }
      case "presets_updated": {
        state.presets = Array.isArray(msg.presets) ? msg.presets : [];
        state.presetWarnings = Array.isArray(msg.warnings) ? msg.warnings : [];
        renderPresetOptions();
        break;
      }
      case "recent_updated": {
        state.recent = Array.isArray(msg.items) ? msg.items : [];
        renderRecentDirs();
        break;
      }
      case "theme_applied": {
        applyThemePayload(msg);
        break;
      }
      case "themes_reloaded": {
        state.themes = Array.isArray(msg.themes) ? msg.themes : [];
        state.themeWarnings = Array.isArray(msg.theme_warnings) ? msg.theme_warnings : [];
        applyThemePayload(msg);
        state.activeThemeActionsApi?.updateWarnings(
          state.themeWarnings,
          tr("common.prefs.theme.reloaded", "Themes reloaded."),
        );
        break;
      }
      case "fonts_listed": {
        if (msg.fonts) {
          state.systemFonts = msg.fonts;
          state.loadingSystemFonts = false;
          state.activeFontPrefsApi?.updateLists({
            systemFonts: state.systemFonts,
            loadingSystemFonts: false,
          });
        }
        break;
      }
      case "user_fonts_updated": {
        if (msg.user_fonts) {
          state.userFonts = msg.user_fonts;
          if (UI && typeof UI.syncUserFontFaces === "function") {
            UI.syncUserFontFaces(state.userFonts.faces || []);
          }
          state.activeFontPrefsApi?.updateLists({
            userFonts: state.userFonts,
          });
        }
        break;
      }
      case "config_updated": {
        if (msg.config) {
          const prevRam = state.config.show_ram_metrics;
          const prevOrder = JSON.stringify(state.colOrder);
          const prevWidths = JSON.stringify(state.colWidths);
          state.config = { ...state.config, ...msg.config };
          state.colOrder = sanitizeColumnOrder(state.config.column_order);
          state.colWidths = sanitizeColumnWidths(state.config.column_widths);
          if (
            prevOrder !== JSON.stringify(state.colOrder) ||
            prevWidths !== JSON.stringify(state.colWidths)
          ) {
            renderDiffHeader();
            applyDiffColumns();
            renderVirtualRows();
          }
          applyZoomScale();
          if (UI && typeof UI.applyFontPreferences === "function") {
            UI.applyFontPreferences({
              uiFont: state.config.ui_font,
              monoFont: state.config.mono_font,
            });
          }
          state.activeFontPrefsApi?.updateLists({
            uiFont: state.config.ui_font,
            monoFont: state.config.mono_font,
          });
          state.activeAccentPrefsApi?.sync({
            accentLight: state.config.accent_light,
            accentDark: state.config.accent_dark,
            effectiveTheme: state.effectiveTheme,
          });
          if (prevRam !== state.config.show_ram_metrics) {
            syncRamTimer();
          }
          renderToolbar();
          renderStatusBar();
        }
        break;
      }
      case "i18n_updated": {
        if (msg.i18n && I18n && typeof I18n.init === "function") {
          I18n.init(msg.i18n);
          boot.i18n = msg.i18n;
          document.documentElement.lang = I18n.getLocale();
          document.documentElement.dir = I18n.getDir();
          I18n.applyDom(document);
          renderDiffHeader();
          applyDiffColumns();
          renderToolbar();
          renderSummaryBar();
          renderStatusBar();
          const prefsModal = document.getElementById("prefs-modal");
          if (prefsModal && !prefsModal.classList.contains("hidden")) {
            const activeTabBtn = prefsModal.querySelector(
              ".prefs-nav-btn[aria-current='page'], .prefs-nav-btn.active",
            );
            const activeTab = activeTabBtn?.getAttribute("data-prefs-tab") || "language";
            openPreferences(activeTab, true);
          }
        }
        break;
      }
      case "update_result": {
        UI.setUpdateResult(msg.result);
        break;
      }
      case "ram_metrics": {
        if (msg.metrics && state.config.show_ram_metrics) {
          state.lastRamBytes = Number(msg.metrics.total_bytes) || 0;
          renderStatusBar();
        }
        break;
      }
      case "dialog": {
        if (msg.spec && UI && typeof UI.openAppDialog === "function") {
          UI.openAppDialog(msg.spec, (choice, spec) => {
            if (spec && spec.id > 0) {
              postIpc("dialog_response", { id: spec.id, choice });
            }
          });
        }
        break;
      }
      case "toast": {
        if (msg.message && UI && typeof UI.showToast === "function") {
          UI.showToast(msg.message);
        }
        break;
      }
      default:
        break;
    }
  };

  function init() {
    applyZoomScale();
    if (UI && typeof UI.applyFontPreferences === "function") {
      UI.applyFontPreferences({
        uiFont: state.config.ui_font,
        monoFont: state.config.mono_font,
      });
    }
    if (UI && typeof UI.syncUserFontFaces === "function" && state.userFonts) {
      UI.syncUserFontFaces(state.userFonts.faces || []);
    }
    renderToolbar();
    renderDiffHeader();
    applyDiffColumns();
    renderPresetOptions();
    renderRules();
    renderRecentDirs();
    renderSummaryBar();
    renderStatusBar();
    wireResizer();
    wireControls();
    syncRamTimer();
    postIpc("ready");
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
