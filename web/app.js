(() => {
  const STORAGE_KEY = "regza_control_selected_profile";

  const state = {
    profiles: [],
    activeProfile: null,
    keys: {},
    toastTimer: null,
  };

  const els = {
    led: document.getElementById("led"),
    profileSelect: document.getElementById("profile-select"),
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
    const now = new Date().toLocaleTimeString("ja-JP", { hour12: false });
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

  async function loadInfo(preferredProfile = null, notify = false) {
    try {
      const data = await apiJson("/api/info");
      state.profiles = data.profiles || [];
      state.keys = data.keys || {};
      renderProfiles(preferredProfile);
      syncKeysWithConfig();
      if (notify) {
        const count = Object.keys(state.keys).length;
        showToast(`設定を再読み込みしました（${count} キー）`);
      }
    } catch (err) {
      setLed("error");
      showToast("初期データの取得に失敗: " + err.message, true);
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
        btn.title = `${label} (${keyName}: regza_config.yaml に未定義)`;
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
      opt.textContent = "未ペアリング";
      els.profileSelect.appendChild(opt);
      state.activeProfile = null;
      els.noProfileBanner.classList.remove("hidden");
      setLed("");
      return;
    }

    els.noProfileBanner.classList.add("hidden");
    const saved = preferredProfile || localStorage.getItem(STORAGE_KEY);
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
    localStorage.setItem(STORAGE_KEY, selectedId);
    setLed("ready");
  }

  async function sendKey(keyName, buttonEl = null) {
    if (!state.keys[keyName.toLowerCase()]) {
      showToast(`未定義のキー: ${keyName}`, true);
      return;
    }

    if (!state.activeProfile) {
      showToast("先にテレビとペアリングしてください", true);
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
      showToast(`送信: ${keyName} (${data.key_code})`);
      appendLog(`${keyName} (${data.key_code}) -> HTTP ${data.status}`);
    } catch (err) {
      setLed("error");
      showToast(`エラー: ${err.message}`, true);
      appendLog(`${keyName} -> ERROR: ${err.message}`, true);
    }
  }

  async function sendRaw(rawCode) {
    const code = rawCode.trim().toUpperCase();
    if (!code) return;
    if (!state.activeProfile) {
      showToast("先にテレビとペアリングしてください", true);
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
      showToast(`RAW送信: ${code}`);
      appendLog(`RAW ${code} -> HTTP ${data.status}`);
    } catch (err) {
      setLed("error");
      showToast(`エラー: ${err.message}`, true);
      appendLog(`RAW ${code} -> ERROR: ${err.message}`, true);
    }
  }

  async function fetchStatus() {
    if (!state.activeProfile) {
      showToast("先にテレビとペアリングしてください", true);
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
      showToast(`ステータス取得失敗: ${err.message}`, true);
      appendLog(`status -> ERROR: ${err.message}`, true);
    }
  }

  // Pairing Modal logic
  function openPairModal() {
    els.pairStep1.classList.remove("hidden");
    els.pairStep2.classList.add("hidden");
    els.pairError1.classList.add("hidden");
    els.pairError2.classList.add("hidden");
    els.pairPin.value = "";
    els.pairModal.classList.remove("hidden");
    setTimeout(() => els.pairHost.focus(), 50);
  }

  function closePairModal(cancelRemote = false) {
    els.pairModal.classList.add("hidden");
    if (cancelRemote) {
      fetch("/api/pair/cancel", { method: "POST" }).catch(() => {});
    }
  }

  els.pairStep1.addEventListener("submit", async (e) => {
    e.preventDefault();
    els.pairError1.classList.add("hidden");
    els.btnPairRequest.disabled = true;
    els.btnPairRequest.textContent = "接続中...";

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
      els.pairHint.textContent = `${data.host}:${data.port} の画面に表示された 4 桁の PIN を入力してください（保存先: ${data.filename}）。`;
      els.pairStep1.classList.add("hidden");
      els.pairStep2.classList.remove("hidden");
      els.pairPin.value = "";
      setTimeout(() => els.pairPin.focus(), 50);
    } catch (err) {
      els.pairError1.textContent = err.message;
      els.pairError1.classList.remove("hidden");
    } finally {
      els.btnPairRequest.disabled = false;
      els.btnPairRequest.textContent = "テレビに PIN を表示";
    }
  });

  els.pairStep2.addEventListener("submit", async (e) => {
    e.preventDefault();
    els.pairError2.classList.add("hidden");
    els.btnPairConfirm.disabled = true;
    els.btnPairConfirm.textContent = "確認中...";

    try {
      const data = await apiJson("/api/pair/confirm", {
        method: "POST",
        body: JSON.stringify({ pin: els.pairPin.value.trim() }),
      });
      closePairModal(false);
      showToast(`ペアリング完了: ${data.profile}`);
      appendLog(`Paired ${data.host} -> ${data.profile}`);
      await loadInfo(data.profile);
    } catch (err) {
      els.pairError2.textContent = err.message;
      els.pairError2.classList.remove("hidden");
    } finally {
      els.btnPairConfirm.disabled = false;
      els.btnPairConfirm.textContent = "ペアリング完了";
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
      localStorage.setItem(STORAGE_KEY, state.activeProfile);
      setLed("ready");
      showToast(`切替: ${els.profileSelect.options[els.profileSelect.selectedIndex].text}`);
    }
  });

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

  loadInfo();
})();
