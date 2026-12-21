(function () {
  const API = "https://api.github.com/repos/Eay-Core/eay-sweep/releases/latest";

  // Interactive Anatomy Storage Sweep Rig controller
  const OFFSETS = [
    [-84.6, -51.3],
    [-28.2, -17.1],
    [28.2, 17.1],
    [84.6, 51.3],
  ];
  const STAGES = [
    {
      readout: "01 · SCAN — jwalk + rayon · 84k entries/s",
      caption: "Parallel scan walks folders read-only, recording sizes, file types, languages, and live peak throughput without touching disk.",
    },
    {
      readout: "02 · JUNK — 27.1 GB reclaimable · 25 kinds",
      caption: "Rebuildable caches (node_modules, target/, Gradle, Xcode, Docker, Windows Temp contents) move to Trash only after confirmation.",
    },
    {
      readout: "03 · DUPE — BLAKE3 3-stage · hash_cache.json",
      caption: "Compares exact size, first 8 KB, then full BLAKE3 hash with cached fingerprints. Smart Select keeps one copy in every group.",
    },
    {
      readout: "04 · VAULT — S3 SigV4 / WebDAV / rclone",
      caption: "Uploads cold folders with checksum verification before moving the local copy to Trash. Restore local backups in one click.",
    },
  ];

  const carriage = document.getElementById("rig-carriage");
  const readout = document.getElementById("rig-readout");
  const caption = document.getElementById("rig-caption");
  const tabs = Array.from(document.querySelectorAll(".rig-tab"));
  const bays = Array.from(document.querySelectorAll(".rig-bay"));

  let active = 0;
  let tourTimer = null;
  const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  function setStage(idx, stopTour) {
    active = (idx + STAGES.length) % STAGES.length;
    const [dx, dy] = OFFSETS[active];
    if (carriage) {
      carriage.style.transform = `translate(${dx}px, ${dy}px)`;
    }
    if (readout) readout.textContent = STAGES[active].readout;
    if (caption) caption.textContent = STAGES[active].caption;
    tabs.forEach((tab, i) => {
      tab.classList.toggle("active", i === active);
      tab.setAttribute("aria-selected", i === active ? "true" : "false");
    });
    bays.forEach((bay) => {
      const bi = Number(bay.getAttribute("data-bay"));
      bay.classList.toggle("dimmed", bi !== active);
    });
    if (stopTour && tourTimer) {
      clearInterval(tourTimer);
      tourTimer = null;
    }
  }

  tabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      setStage(Number(tab.getAttribute("data-stage")), true);
    });
  });

  bays.forEach((bay) => {
    bay.addEventListener("click", () => {
      setStage(Number(bay.getAttribute("data-bay")), true);
    });
  });

  document.addEventListener("keydown", (e) => {
    if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA")) return;
    if (e.key === "ArrowRight") setStage(active + 1, true);
    if (e.key === "ArrowLeft") setStage(active - 1, true);
  });

  setStage(0, false);
  if (!reduced) {
    tourTimer = setInterval(() => setStage(active + 1, false), 3600);
  }

  // OS detection & live GitHub Releases download wiring
  function detectOS() {
    const ua = navigator.userAgent.toLowerCase();
    if (ua.includes("win")) return "windows";
    if (ua.includes("mac")) return "macos";
    if (ua.includes("linux")) return "linux";
    return "macos";
  }

  function formatSize(bytes) {
    if (!bytes || bytes <= 0) return "";
    return `${(bytes / 1_000_000).toFixed(1)} MB`;
  }

  const os = detectOS();
  const osCell = document.querySelector(`.dl-cell[data-os="${os}"]`);
  if (osCell) osCell.classList.add("recommended");

  fetch(API, { headers: { Accept: "application/vnd.github+json" } })
    .then((res) => (res.ok ? res.json() : null))
    .then((rel) => {
      if (!rel || !rel.tag_name) return;
      const tag = rel.tag_name;
      const verEl = document.getElementById("nav-ver");
      if (verEl) verEl.textContent = tag;

      const assets = Array.isArray(rel.assets) ? rel.assets : [];
      const find = (suffix) => assets.find((a) => a.name && a.name.endsWith(suffix));

      const mac = find("macos-arm64.zip");
      const winSetup = find("windows-x64-setup.exe");
      const winZip = find("windows-x64.zip");
      const linux = find("linux-x64.tar.gz");

      const bind = (id, asset, label) => {
        const el = document.getElementById(id);
        if (!el || !asset) return;
        el.href = asset.browser_download_url;
        const size = formatSize(asset.size);
        el.textContent = size ? `${label} (${size})` : label;
      };

      bind("dl-macos", mac, `Download ${tag} .zip`);
      bind("dl-windows-setup", winSetup, `Download ${tag} setup.exe`);
      bind("dl-windows-zip", winZip, "Portable .zip");
      bind("dl-linux", linux, `Download ${tag} .tar.gz`);

      const primaryBtn = document.getElementById("primary-download");
      const primaryLabel = document.getElementById("primary-download-label");
      if (primaryBtn && primaryLabel) {
        if (os === "windows" && winSetup) {
          primaryBtn.href = winSetup.browser_download_url;
          primaryLabel.textContent = `Download ${tag} for Windows`;
        } else if (os === "linux" && linux) {
          primaryBtn.href = linux.browser_download_url;
          primaryLabel.textContent = `Download ${tag} for Linux`;
        } else if (mac) {
          primaryBtn.href = mac.browser_download_url;
          primaryLabel.textContent = `Download ${tag} for macOS`;
        }
      }
    })
    .catch(() => {
      // Keep default links to GitHub Releases.
    });
})();
