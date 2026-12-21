(function () {
  const API = "https://api.github.com/repos/Eay-Core/eay-sweep/releases/latest";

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
  const osCard = document.querySelector(`.dl-card[data-os="${os}"]`);
  if (osCard) osCard.classList.add("recommended");

  const primaryBtn = document.getElementById("primary-download");
  const primaryLabel = document.getElementById("primary-download-label");

  fetch(API, { headers: { Accept: "application/vnd.github+json" } })
    .then((res) => (res.ok ? res.json() : null))
    .then((rel) => {
      if (!rel || !rel.tag_name) return;
      const tag = rel.tag_name;
      const label = document.getElementById("release-label");
      const pill = document.getElementById("release-pill");
      if (label) label.textContent = `${tag} · Signed & Notarized on macOS`;
      if (pill && rel.html_url) pill.href = rel.html_url;

      const assets = Array.isArray(rel.assets) ? rel.assets : [];
      const find = (suffix) => assets.find((a) => a.name && a.name.endsWith(suffix));

      const mac = find("macos-arm64.zip");
      const winSetup = find("windows-x64-setup.exe");
      const winZip = find("windows-x64.zip");
      const linux = find("linux-x64.tar.gz");

      const bind = (id, asset, fallbackText) => {
        const el = document.getElementById(id);
        if (!el || !asset) return;
        el.href = asset.browser_download_url;
        const size = formatSize(asset.size);
        el.textContent = size ? `${fallbackText} (${size})` : fallbackText;
      };

      bind("dl-macos", mac, `Download ${tag} .zip`);
      bind("dl-windows-setup", winSetup, `Download ${tag} setup.exe`);
      bind("dl-windows-zip", winZip, "Portable .zip");
      bind("dl-linux", linux, `Download ${tag} .tar.gz`);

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
      // Keep default links to GitHub Releases if rate-limited or offline.
    });
})();
