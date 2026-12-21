(function () {
  const API = "https://api.github.com/repos/Eay-Core/eay-sweep/releases/latest";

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
