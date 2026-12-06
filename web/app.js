(() => {
  const PROFILE_STORAGE_KEY = "regza_control_selected_profile";
  const LANG_STORAGE_KEY = "regza_control_lang";
  const SUPPORTED_LANGS = ["ja", "en"];

  const state = {
    profiles: [],
    activeProfile: null,
    keys: {},
    toastTimer: null,
    lang: "ja",
    serverDefaultLang: "auto",
    locales: {},
    pendingPairMeta: null,
    pairRequesting: false,
    pairConfirming: false,
  };

  const els = {
    led: document.getElementById("led"),
    profileSelect: document.getElementById("profile-select"),
    langSelect: document.getElementById("lang-select"),
    noProfileBanner: document.getElementById("no-profile-banner"),
    btnStatus: document.getElementById("btn-status"),
    btnReload: document.getElementById("btn-reload"),
    btnOpenPair: document.getElementById("btn-open-pair"),
    btnBannerPair: document.getElementById("btn-banner-pair"),
    btnShortcuts: document.getElementById("btn-shortcuts"),
    customKeysPanel: document.getElementById("custom-keys-panel"),
    customKeysGrid: document.getElementById("custom-keys-grid"),
    auxDirectPanel: document.getElementById("aux-direct-panel"),
    auxExtraPanel: document.getElementById("aux-extra-panel"),
    rawForm: document.getElementById("raw-form"),
    rawInput: document.getElementById("raw-input"),
    statusOutput: document.getElementById("status-output"),
    logList: document.getElementById("log-list"),
    toast: document.getElementById("toast"),
    pairModal: document.getElementById("pair-modal"),
    pairStep1: document.getElementById("pair-step1"),
    pairStep2: document.getElementById("pair-step2"),
    pairHost: document.getElementById("pair-host"),
    pairPort: document.getElementById("pair-port"),
    pairFilename: document.getElementById("pair-filename"),
    pairUserId: document.getElementById("pair-userid"),
    pairPin: document.getElementById("pair-pin"),
    pairHint: document.getElementById("pair-hint"),
    pairError1: document.getElementById("pair-error-1"),
    pairError2: document.getElementById("pair-error-2"),
    btnPairRequest: document.getElementById("btn-pair-request"),
    btnPairConfirm: document.getElementById("btn-pair-confirm"),
    btnPairCancel: document.getElementById("btn-pair-cancel"),
    shortcutsModal: document.getElementById("shortcuts-modal"),
  };

  function safeStorageGet(key) {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  }

  function safeStorageSet(key, value) {
    try {
      localStorage.setItem(key, value);
    } catch {
      // Ignore storage errors (e.g. private browsing restrictions)
    }
  }

  function normalizeLang(raw) {
    if (!raw || typeof raw !== "string") return null;
    const base = raw.trim().toLowerCase().replace("_", "-").split("-")[0];
    return SUPPORTED_LANGS.includes(base) ? base : null;
  }

  function getQueryLang() {
    try {
      const params = new URLSearchParams(window.location.search);
      return normalizeLang(params.get("lang"));
    } catch {
      return null;
    }
  }

  function detectBrowserLang() {
    const candidates =
      Array.isArray(navigator.languages) && navigator.languages.length > 0
        ? navigator.languages
        : [navigator.language || navigator.userLanguage || ""];
    for (const lang of candidates) {
      const normalized = normalizeLang(lang);
      if (normalized) return normalized;
    }
    return "en";
  }

  function resolveInitialLang(serverDefaultLang) {
    const fromQuery = getQueryLang();
    if (fromQuery) return fromQuery;

    const fromStorage = normalizeLang(safeStorageGet(LANG_STORAGE_KEY));
    if (fromStorage) return fromStorage;

    const fromServer = normalizeLang(serverDefaultLang);
    if (fromServer) return fromServer;

    return detectBrowserLang();
  }

  function t(key, params = null) {
    const dict = state.locales[state.lang] || state.locales.en || state.locales.ja || {};
    let template = dict[key];
    if (template === undefined) {
      template = key;
    }
    if (!params) return template;
    return template.replace(/\{(\w+)\}/g, (_, name) =>
      params[name] !== undefined ? String(params[name]) : `{${name}}`
    );
  }

  async function loadLocale(lang) {
    const target = normalizeLang(lang) || "en";
    if (state.locales[target]) {
      return state.locales[target];
    }
    const res = await fetch(`/locales/${target}.json`);
    if (!res.ok) {
      throw new Error(`Failed to load locale ${target}: HTTP ${res.status}`);
    }
    const dict = await res.json();
    state.locales[target] = dict;
    return dict;
  }

  function applyTranslations() {
    document.documentElement.lang = state.lang;
    document.title = t("page.title");
    if (els.langSelect) {
      els.langSelect.value = state.lang;
    }

    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.dataset.i18n);
    });
    document.querySelectorAll("[data-i18n-title]").forEach((el) => {
      el.title = t(el.dataset.i18nTitle);
    });
    document.querySelectorAll("[data-i18n-placeholder]").forEach((el) => {
      el.placeholder = t(el.dataset.i18nPlaceholder);
    });
    document.querySelectorAll("[data-i18n-aria-label]").forEach((el) => {
      el.setAttribute("aria-label", t(el.dataset.i18nAriaLabel));
    });

    if (state.pendingPairMeta) {
      els.pairHint.textContent = t("pair.hint_target", state.pendingPairMeta);
    }
    if (state.pairRequesting) {
      els.btnPairRequest.textContent = t("pair.connecting");
    }
    if (state.pairConfirming) {
      els.btnPairConfirm.textContent = t("pair.verifying");
    }
  }

  async function setLanguage(lang, { persist = false, notify = false } = {}) {
    const target = normalizeLang(lang) || "en";
    try {
      await loadLocale(target);
      state.lang = target;
      if (persist) {
        safeStorageSet(LANG_STORAGE_KEY, target);
      }
      applyTranslations();
      renderProfiles(state.activeProfile);
      syncKeysWithConfig();
      if (notify) {
        showToast(t("toast.lang_switched", { lang: t("meta.name") }));
      }
    } catch (err) {
      showToast(t("toast.error", { error: err.message }), true);
    }
  }

  function setLed(mode) {
    els.led.className = "led " + mode;
  }

  function showToast(msg, isError = false) {
    els.toast.textContent = msg;
    els.toast.classList.toggle("error", isError);
    els.toast.classList.add("show");
    clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => {
      els.toast.classList.remove("show");
    }, 2200);
  }

  function appendLog(text, isError = false) {
    const li = document.createElement("li");
    const locale = state.locales[state.lang]?.["meta.time_locale"] || "en-US";
    const now = new Date().toLocaleTimeString(locale, { hour12: false });
    li.textContent = `[${now}] ${text}`;
    li.className = isError ? "err" : "ok";
    els.logList.prepend(li);
    while (els.logList.children.length > 30) {
      els.logList.removeChild(els.logList.lastChild);
    }
  }

  async function apiJson(url, options = {}) {
    const res = await fetch(url, {
      headers: { "Content-Type": "application/json" },
      ...options,
    });
    const data = await res.json().catch(() => ({ ok: false, error: `HTTP ${res.status}` }));
    if (!res.ok || data.ok === false) {
      throw new Error(data.error || `HTTP ${res.status}`);
    }
    return data;
  }

  async function loadInfo(preferredProfile = null, notify = false, isInitial = false) {
    try {
      const data = await apiJson("/api/info");
      state.profiles = data.profiles || [];
      state.keys = data.keys || {};
      if (data.default_lang) {
        state.serverDefaultLang = data.default_lang;
      }

      if (isInitial) {
        const initialLang = resolveInitialLang(state.serverDefaultLang);
        await loadLocale(initialLang);
        state.lang = initialLang;
        applyTranslations();
      }

      renderProfiles(preferredProfile);
      syncKeysWithConfig();
      if (notify) {
        const count = Object.keys(state.keys).length;
        showToast(t("toast.reloaded", { count }));
      }
    } catch (err) {
      if (isInitial) {
        const fallbackLang = resolveInitialLang("auto");
        await loadLocale(fallbackLang).catch(() => {});
        state.lang = fallbackLang;
        applyTranslations();
      }
      setLed("error");
      showToast(t("toast.init_failed", { error: err.message }), true);
    }
  }

  /**
   * Synchronize static handset/panel buttons with regza_config.yaml key_map:
   * - Defined keys get tooltips showing their actual hex code.
   * - Undefined keys on the physical handset are dimmed/disabled to preserve geometry.
   * - Undefined keys in auxiliary panels are hidden (and empty panels are hidden).
   * - Any extra/custom keys in regza_config.yaml not in the static layout are auto-generated.
   */
  function syncKeysWithConfig() {
    const keys = state.keys || {};
    const placedKeys = new Set();

    // Remove previously generated custom buttons before collecting static buttons
    els.customKeysGrid.innerHTML = "";

    const staticButtons = document.querySelectorAll("[data-key]");
    staticButtons.forEach((btn) => {
      const keyName = (btn.dataset.key || "").toLowerCase();
      if (!keyName) return;
      placedKeys.add(keyName);

      const code = keys[keyName];
      const inHandset = Boolean(btn.closest(".remote-handset"));
      const label = (btn.getAttribute("aria-label") || btn.textContent || keyName).trim();

      if (code) {
        btn.disabled = false;
        btn.classList.remove("key-missing", "hidden");
        btn.title = `${label} [${keyName}: ${code}]`;
      } else if (inHandset) {
        btn.disabled = true;
        btn.classList.add("key-missing");
        btn.title = t("tooltip.key_missing", { label, key: keyName });
      } else {
        btn.disabled = true;
        btn.classList.add("hidden");
      }
    });

    // Hide auxiliary panels if all their buttons were hidden
    for (const panel of [els.auxDirectPanel, els.auxExtraPanel]) {
      if (!panel) continue;
      const visibleCount = panel.querySelectorAll("[data-key]:not(.hidden)").length;
      panel.classList.toggle("hidden", visibleCount === 0);
    }

    // Dynamically render any extra keys defined in regza_config.yaml
    const customKeyNames = Object.keys(keys)
      .filter((k) => !placedKeys.has(k.toLowerCase()))
      .sort((a, b) => a.localeCompare(b));

    if (customKeyNames.length > 0) {
      const frag = document.createDocumentFragment();
      for (const keyName of customKeyNames) {
        const code = keys[keyName];
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "pbtn";
        btn.dataset.key = keyName;
        btn.title = `${keyName} (${code})`;

        const nameSpan = document.createElement("span");
        nameSpan.textContent = keyName;
        const codeSpan = document.createElement("span");
        codeSpan.className = "key-code-sub";
        codeSpan.textContent = code;

        btn.appendChild(nameSpan);
        btn.appendChild(codeSpan);
        frag.appendChild(btn);
      }
      els.customKeysGrid.appendChild(frag);
      els.customKeysPanel.classList.remove("hidden");
    } else {
      els.customKeysPanel.classList.add("hidden");
    }
  }

  function renderProfiles(preferredProfile = null) {
    els.profileSelect.innerHTML = "";

    if (state.profiles.length === 0) {
      const opt = document.createElement("option");
      opt.value = "";
      opt.textContent = t("profile.unpaired");
      els.profileSelect.appendChild(opt);
      state.activeProfile = null;
      els.noProfileBanner.classList.remove("hidden");
      setLed("");
      return;
    }

    els.noProfileBanner.classList.add("hidden");
    const saved = preferredProfile || safeStorageGet(PROFILE_STORAGE_KEY);
    let selectedId = state.profiles[0].id;
    if (saved && state.profiles.some((p) => p.id === saved)) {
      selectedId = saved;
    }

    for (const p of state.profiles) {
      const opt = document.createElement("option");
      opt.value = p.id;
      opt.textContent = `${p.name} (${p.host})`;
      if (p.id === selectedId) opt.selected = true;
      els.profileSelect.appendChild(opt);
    }

    state.activeProfile = selectedId;
    safeStorageSet(PROFILE_STORAGE_KEY, selectedId);
    setLed("ready");
  }

  async function sendKey(keyName, buttonEl = null) {
    if (!state.keys[keyName.toLowerCase()]) {
      showToast(t("toast.undefined_key", { key: keyName }), true);
      return;
    }

    if (!state.activeProfile) {
      showToast(t("toast.pair_required"), true);
      openPairModal();
      return;
    }

    if (buttonEl) {
      buttonEl.classList.add("pressed");
      setTimeout(() => buttonEl.classList.remove("pressed"), 140);
    }

    setLed("sending");
    try {
      const data = await apiJson("/api/key", {
        method: "POST",
        body: JSON.stringify({ profile: state.activeProfile, key: keyName }),
      });
      setLed("ready");
      showToast(t("toast.sent_key", { key: keyName, code: data.key_code }));
      appendLog(`${keyName} (${data.key_code}) -> HTTP ${data.status}`);
    } catch (err) {
      setLed("error");
      showToast(t("toast.error", { error: err.message }), true);
      appendLog(`${keyName} -> ERROR: ${err.message}`, true);
    }
  }

  async function sendRaw(rawCode) {
    const code = rawCode.trim().toUpperCase();
    if (!code) return;
    if (!state.activeProfile) {
      showToast(t("toast.pair_required"), true);
      openPairModal();
      return;
    }

    setLed("sending");
    try {
      const data = await apiJson("/api/key", {
        method: "POST",
        body: JSON.stringify({ profile: state.activeProfile, raw: code }),
      });
      setLed("ready");
      showToast(t("toast.sent_raw", { code }));
      appendLog(`RAW ${code} -> HTTP ${data.status}`);
    } catch (err) {
      setLed("error");
      showToast(t("toast.error", { error: err.message }), true);
      appendLog(`RAW ${code} -> ERROR: ${err.message}`, true);
    }
  }

  async function fetchStatus() {
    if (!state.activeProfile) {
      showToast(t("toast.pair_required"), true);
      return;
    }
    setLed("sending");
    try {
      const q = encodeURIComponent(state.activeProfile);
      const data = await apiJson(`/api/status?profile=${q}`);
      setLed("ready");
      const formatted = data.json
        ? JSON.stringify(data.json, null, 2)
        : data.body || "(empty)";
      els.statusOutput.textContent = `HTTP ${data.status}\n${formatted}`;
      els.statusOutput.classList.remove("hidden");
      appendLog(`status -> HTTP ${data.status}`);
    } catch (err) {
      setLed("error");
      showToast(t("toast.status_failed", { error: err.message }), true);
      appendLog(`status -> ERROR: ${err.message}`, true);
    }
  }

  // Pairing Modal logic
  function openPairModal() {
    state.pendingPairMeta = null;
    els.pairHint.textContent = t("pair.hint_default");
    els.pairStep1.classList.remove("hidden");
    els.pairStep2.classList.add("hidden");
    els.pairError1.classList.add("hidden");
    els.pairError2.classList.add("hidden");
    els.pairPin.value = "";
    els.pairModal.classList.remove("hidden");
    setTimeout(() => els.pairHost.focus(), 50);
  }

  function closePairModal(cancelRemote = false) {
    state.pendingPairMeta = null;
    els.pairModal.classList.add("hidden");
    if (cancelRemote) {
      fetch("/api/pair/cancel", { method: "POST" }).catch(() => {});
    }
  }

  els.pairStep1.addEventListener("submit", async (e) => {
    e.preventDefault();
    els.pairError1.classList.add("hidden");
    state.pairRequesting = true;
    els.btnPairRequest.disabled = true;
    els.btnPairRequest.textContent = t("pair.connecting");

    try {
      const port = parseInt(els.pairPort.value, 10) || 4430;
      const data = await apiJson("/api/pair/start", {
        method: "POST",
        body: JSON.stringify({
          host: els.pairHost.value.trim(),
          port,
          user_id: els.pairUserId.value.trim() || null,
          filename: els.pairFilename.value.trim() || null,
        }),
      });
      state.pendingPairMeta = {
        host: data.host,
        port: data.port,
        filename: data.filename,
      };
      els.pairHint.textContent = t("pair.hint_target", state.pendingPairMeta);
      els.pairStep1.classList.add("hidden");
      els.pairStep2.classList.remove("hidden");
      els.pairPin.value = "";
      setTimeout(() => els.pairPin.focus(), 50);
    } catch (err) {
      els.pairError1.textContent = err.message;
      els.pairError1.classList.remove("hidden");
    } finally {
      state.pairRequesting = false;
      els.btnPairRequest.disabled = false;
      els.btnPairRequest.textContent = t("pair.request_pin");
    }
  });

  els.pairStep2.addEventListener("submit", async (e) => {
    e.preventDefault();
    els.pairError2.classList.add("hidden");
    state.pairConfirming = true;
    els.btnPairConfirm.disabled = true;
    els.btnPairConfirm.textContent = t("pair.verifying");

    try {
      const data = await apiJson("/api/pair/confirm", {
        method: "POST",
        body: JSON.stringify({ pin: els.pairPin.value.trim() }),
      });
      closePairModal(false);
      showToast(t("toast.pair_success", { profile: data.profile }));
      appendLog(`Paired ${data.host} -> ${data.profile}`);
      await loadInfo(data.profile);
    } catch (err) {
      els.pairError2.textContent = err.message;
      els.pairError2.classList.remove("hidden");
    } finally {
      state.pairConfirming = false;
      els.btnPairConfirm.disabled = false;
      els.btnPairConfirm.textContent = t("pair.confirm");
    }
  });

  els.btnPairCancel.addEventListener("click", () => closePairModal(true));

  document.querySelectorAll("[data-close-modal]").forEach((el) => {
    el.addEventListener("click", () => {
      const inStep2 = !els.pairStep2.classList.contains("hidden");
      closePairModal(inStep2);
    });
  });

  // Shortcuts Modal
  els.btnShortcuts.addEventListener("click", () => {
    els.shortcutsModal.classList.remove("hidden");
  });
  document.querySelectorAll("[data-close-shortcuts]").forEach((el) => {
    el.addEventListener("click", () => els.shortcutsModal.classList.add("hidden"));
  });

  // Event delegation for both static and dynamically generated [data-key] buttons
  document.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-key]");
    if (!btn || btn.disabled) return;
    sendKey(btn.dataset.key, btn);
  });

  els.profileSelect.addEventListener("change", () => {
    state.activeProfile = els.profileSelect.value || null;
    if (state.activeProfile) {
      safeStorageSet(PROFILE_STORAGE_KEY, state.activeProfile);
      setLed("ready");
      const label = els.profileSelect.options[els.profileSelect.selectedIndex].text;
      showToast(t("toast.profile_switched", { profile: label }));
    }
  });

  if (els.langSelect) {
    els.langSelect.addEventListener("change", () => {
      setLanguage(els.langSelect.value, { persist: true, notify: true });
    });
  }

  els.btnStatus.addEventListener("click", fetchStatus);
  els.btnReload.addEventListener("click", () => loadInfo(state.activeProfile, true));
  els.btnOpenPair.addEventListener("click", openPairModal);
  els.btnBannerPair.addEventListener("click", openPairModal);

  els.rawForm.addEventListener("submit", (e) => {
    e.preventDefault();
    sendRaw(els.rawInput.value);
  });

  // Keyboard shortcuts
  const KEY_BINDINGS = {
    ArrowUp: "up",
    ArrowDown: "down",
    ArrowLeft: "left",
    ArrowRight: "right",
    Enter: "ok",
    Backspace: "back",
    Escape: "back",
    "+": "vol_up",
    "=": "vol_up",
    "-": "vol_down",
    m: "mute",
    M: "mute",
    PageUp: "ch_up",
    PageDown: "ch_down",
    h: "home",
    H: "home",
    g: "guide",
    G: "guide",
    i: "input",
    I: "input",
    " ": "pause",
  };

  document.addEventListener("keydown", (e) => {
    const tag = (e.target && e.target.tagName) || "";
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (!els.pairModal.classList.contains("hidden") || !els.shortcutsModal.classList.contains("hidden")) {
      if (e.key === "Escape") {
        els.shortcutsModal.classList.add("hidden");
        const inStep2 = !els.pairStep2.classList.contains("hidden");
        closePairModal(inStep2);
      }
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;

    let cmd = KEY_BINDINGS[e.key];
    if (!cmd && /^[1-9]$/.test(e.key)) {
      cmd = e.key;
    }
    if (cmd) {
      e.preventDefault();
      const btn = document.querySelector(`[data-key="${cmd}"]`);
      sendKey(cmd, btn);
    }
  });

  loadInfo(null, false, true);
})();
