// Tour of the app: one picture, picked by page and theme.
(function () {
  const PAGES = {
    overview: {
      alt: "The Overview of a home folder: 193.4 GB used, 51.3 GB of it reclaimable, with a map of the biggest folders.",
      note: "The whole folder at a glance: which files, which folders, and how much you can clear. Click a block to go inside.",
    },
    explorer: {
      alt: "The Explorer in a Developer folder, sorted by size, with details and actions for the selected project.",
      note: "Browse folders by their real size. Copy a file, drag it into another app, or back it up from the Inspector.",
    },
    junk: {
      alt: "The Junk page with ten kinds of build output and caches, four of them selected to move 40.7 GB to the Trash.",
      note: "Build output and caches, grouped by the tool that made them. Your tools create them again on the next build or install.",
    },
    duplicates: {
      alt: "The Duplicates page with three files that have copies. The oldest copy of each is kept.",
      note: "Files are compared by their contents, not their names. Keep the oldest or the newest: one copy always stays.",
    },
  };
  const shot = document.getElementById("tour-shot");
  const note = document.getElementById("tour-note");
  const panel = document.getElementById("tour-panel");
  const tabs = Array.from(document.querySelectorAll("#tour-tabs button"));
  const themes = Array.from(document.querySelectorAll("#tour-theme button"));
  let page = "overview";
  let theme = "dark";

  const src = (p, t) => `assets/app/${p}-${t}.webp`;
  const preload = (p, t) => { new Image().src = src(p, t); };

  function show() {
    tabs.forEach((b) => {
      const on = b.dataset.shot === page;
      b.setAttribute("aria-selected", String(on));
      b.tabIndex = on ? 0 : -1;
      if (on) panel.setAttribute("aria-labelledby", b.id);
    });
    themes.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.theme === theme)));
    shot.src = src(page, theme);
    shot.alt = PAGES[page].alt;
    note.textContent = PAGES[page].note;
  }

  tabs.forEach((b, i) => {
    b.addEventListener("click", () => { page = b.dataset.shot; show(); });
    b.addEventListener("pointerenter", () => preload(b.dataset.shot, theme));
    b.addEventListener("keydown", (e) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (!step) return;
      const next = tabs[(i + step + tabs.length) % tabs.length];
      next.focus();
      next.click();
    });
  });
  themes.forEach((b) => {
    b.addEventListener("click", () => { theme = b.dataset.theme; show(); });
    b.addEventListener("pointerenter", () => preload(page, b.dataset.theme));
  });
})();

// Downloads: put the visitor's system first and link straight to the latest files.
(function () {
  const API = "https://api.github.com/repos/Eay-Core/eay-sweep/releases/latest";
  const NAMES = { macos: "macOS", windows: "Windows", linux: "Linux" };

  // Phones match none: there is nothing to install on them.
  function detectOS() {
    const ua = navigator.userAgent.toLowerCase();
    if (/android|iphone|ipad/.test(ua)) return null;
    if (ua.includes("win")) return "windows";
    if (ua.includes("mac")) return "macos";
    if (ua.includes("linux")) return "linux";
    return null;
  }

  const os = detectOS();
  const primary = document.getElementById("primary-download");
  if (os) {
    document.querySelectorAll(".dl-cell").forEach((el) => {
      el.classList.toggle("recommended", el.dataset.os === os);
    });
    primary.textContent = `Download for ${NAMES[os]}`;
  } else {
    primary.href = "#downloads";
  }

  fetch(API, { headers: { Accept: "application/vnd.github+json" } })
    .then((res) => (res.ok ? res.json() : null))
    .then((rel) => {
      if (!rel || !rel.tag_name || !Array.isArray(rel.assets)) return;
      document.getElementById("latest-version").textContent = rel.tag_name;
      const bind = (id, suffix) => {
        const asset = rel.assets.find((a) => a.name && a.name.endsWith(suffix));
        const el = document.getElementById(id);
        if (!asset) return;
        el.href = asset.browser_download_url;
        el.textContent += ` (${(asset.size / 1e6).toFixed(1)} MB)`;
      };
      bind("dl-macos", "macos-arm64.zip");
      bind("dl-windows-setup", "windows-x64-setup.exe");
      bind("dl-windows-zip", "windows-x64.zip");
      bind("dl-linux", "linux-x64.tar.gz");
      const direct = { macos: "dl-macos", windows: "dl-windows-setup", linux: "dl-linux" }[os];
      if (direct) primary.href = document.getElementById(direct).href;
    })
    .catch(() => {
      // The links keep pointing at the release page.
    });
})();
