// 3D ASCII Disk Scanning-to-Cleaning Engine (zero-dependency canvas renderer).
// Renders a Z-buffered 3D platter stack with rotating sweep beam, elevated junk clusters,
// ascending cleanup particles, actuator arm, and interactive drag-to-orbit.
(function () {
  const canvas = document.getElementById("ascii-disk-canvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const readoutEl = document.getElementById("rig-readout");
  const captionEl = document.getElementById("rig-caption");
  const metricLeftEl = document.getElementById("ascii-metric-left");
  const metricRightEl = document.getElementById("ascii-metric-right");
  const progressBarEl = document.getElementById("ascii-progress-bar");
  const statusDotEl = document.getElementById("ascii-status-dot");
  const tabs = Array.from(document.querySelectorAll(".rig-tab"));

  const STAGES = [
    {
      name: "SCAN",
      readout: "01 · SCAN — jwalk + rayon · 84k entries/s",
      caption: "Parallel scan walks folders read-only, recording sizes, file types, languages, and live peak throughput without touching disk.",
      duration: 3600,
    },
    {
      name: "JUNK",
      readout: "02 · JUNK — 27.1 GB flagged · 25 kinds",
      caption: "Rebuildable caches (node_modules, target/, Gradle, Xcode, Docker, Windows Temp contents) rise out of the platter map before confirmation.",
      duration: 3200,
    },
    {
      name: "CLEAN",
      readout: "03 · CLEAN — BLAKE3 + Trash-first sweep",
      caption: "Duplicates and flagged caches dissolve off the disk surface into OS Trash with 1-click non-overwriting Undo logged in history.json.",
      duration: 3800,
    },
    {
      name: "VAULT",
      readout: "04 · VAULT — S3 SigV4 / WebDAV verified",
      caption: "Cold archives stay verified by BLAKE3 checksum before offload; the disk settles back into a clean, uniform healthy state.",
      duration: 3000,
    },
  ];

  // Character ramps by surface role
  const RAMP_SURFACE = " .:-=+*#%@";
  const RAMP_RIM = ".:-=#@";
  const RAMP_JUNK = "%#@&";
  const RAMP_CLEAN = ".:=*+";

  // Deterministic pseudo-random sector classification (junk + dupe clusters)
  const PLATTERS = 3;
  const PLATTER_Y = [-0.58, 0.0, 0.58];
  const OUTER_R = 1.48;
  const INNER_R = 0.34;
  const TRACKS = 11;
  const SECTORS = 56;

  function hash(a, b, c) {
    let n = Math.sin(a * 127.1 + b * 311.7 + c * 74.7) * 43758.5453;
    return n - Math.floor(n);
  }

  // Classify each sector cell as 0 = healthy, 1 = junk cluster, 2 = duplicate block
  const cellType = [];
  const cellJitter = [];
  for (let p = 0; p < PLATTERS; p++) {
    for (let r = 0; r < TRACKS; r++) {
      for (let s = 0; s < SECTORS; s++) {
        const ang = (s / SECTORS) * Math.PI * 2;
        const n = hash(p * 3.1, r * 1.7, s * 2.3);
        const clusterA = Math.sin(ang * 3 + p * 2.1 + r * 0.45);
        const clusterB = Math.cos(ang * 2 - p * 1.4 - r * 0.35);
        let t = 0;
        if (r >= 2 && r <= 9) {
          if (clusterA > 0.62 && n > 0.32) t = 1; // junk
          else if (clusterB > 0.72 && n > 0.45) t = 2; // duplicate
        }
        cellType.push(t);
        cellJitter.push(n);
      }
    }
  }

  function idxCell(p, r, s) {
    return (p * TRACKS + r) * SECTORS + (s % SECTORS);
  }

  // Floating cleanup particles emitted during CLEAN stage
  const particles = [];
  function spawnParticle(x, y, z, color) {
    if (particles.length > 130) return;
    particles.push({
      x,
      y,
      z,
      vx: (Math.random() - 0.5) * 0.45,
      vy: 0.9 + Math.random() * 1.15,
      vz: (Math.random() - 0.5) * 0.45,
      life: 1.0,
      decay: 0.8 + Math.random() * 0.7,
      ch: Math.random() > 0.45 ? "*" : Math.random() > 0.5 ? "+" : "·",
      color,
    });
  }

  // State
  let stage = 0;
  let stageTime = 0;
  let globalTime = 0;
  let lastTs = 0;
  let autoCycle = true;
  let paused = false;

  // Camera orbit state (clean isometric-like elevation keeps all 3 platters distinct)
  const homeYaw = -0.46;
  const homePitch = 0.34;
  let yaw = homeYaw;
  let pitch = homePitch;
  let targetYaw = homeYaw;
  let targetPitch = homePitch;
  let dragging = false;
  let lastPointerX = 0;
  let lastPointerY = 0;

  const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Responsive canvas grid sizing
  let cssW = 600;
  let cssH = 380;
  let cols = 76;
  let rows = 30;
  let charW = 7.8;
  let charH = 12.6;
  let dpr = 1;

  // Pre-allocated Z-buffer & cell buffers
  let zbuf = new Float32Array(cols * rows);
  let chbuf = new Array(cols * rows);
  let clbuf = new Array(cols * rows);

  function resize() {
    const rect = canvas.getBoundingClientRect();
    if (rect.width < 10 || rect.height < 10) return;
    cssW = rect.width;
    cssH = rect.height;
    dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(cssW * dpr);
    canvas.height = Math.round(cssH * dpr);

    // Choose crisp monospace cell size scaled to container width
    const fontSize = Math.max(8.5, Math.min(10.0, cssW / 60));
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.font = `500 ${fontSize}px "IBM Plex Mono", ui-monospace, SFMono-Regular, Menlo, monospace`;
    ctx.textBaseline = "middle";
    ctx.textAlign = "center";

    charW = ctx.measureText("M").width * 1.02;
    charH = fontSize * 1.12;
    cols = Math.max(56, Math.floor(cssW / charW));
    rows = Math.max(24, Math.floor(cssH / charH));

    zbuf = new Float32Array(cols * rows);
    chbuf = new Array(cols * rows);
    clbuf = new Array(cols * rows);
  }

  function clearBuffers() {
    zbuf.fill(-1e9);
    chbuf.fill(" ");
    clbuf.fill("#666a72");
  }

  function plot(x, y, z, ch, color, cosY, sinY, cosP, sinP, scale, cx, cy) {
    // Rotate around Y (yaw)
    const x1 = x * cosY + z * sinY;
    const z1 = -x * sinY + z * cosY;
    // Rotate around X (pitch)
    const y2 = y * cosP - z1 * sinP;
    const z2 = y * sinP + z1 * cosP;

    // Pure orthographic-style projection keeps vertical spindle & actuator pillar razor-straight
    const sx = cx + x1 * scale;
    const sy = cy - y2 * scale * 0.96;

    const col = Math.floor(sx / charW);
    const row = Math.floor(sy / charH);
    if (col < 1 || col >= cols - 1 || row < 1 || row >= rows - 1) return;

    const i = row * cols + col;
    if (z2 > zbuf[i]) {
      zbuf[i] = z2;
      chbuf[i] = ch;
      clbuf[i] = color;
    }
  }

  function setStage(idx, fromUser) {
    stage = (idx + STAGES.length) % STAGES.length;
    stageTime = 0;
    if (fromUser) {
      autoCycle = false;
    }
    if (readoutEl) readoutEl.textContent = STAGES[stage].readout;
    if (captionEl) captionEl.textContent = STAGES[stage].caption;
    tabs.forEach((tab, i) => {
      tab.classList.toggle("active", i === stage);
      tab.setAttribute("aria-selected", i === stage ? "true" : "false");
    });
    if (reduced) {
      renderFrame(0.016, true);
    }
  }

  // Expose tiny helper for testing/inspection
  window.__eayAsciiSetStage = (idx, progress) => {
    setStage(idx, true);
    stageTime = (progress ?? 0.55) * STAGES[stage].duration;
    globalTime = 2.4 + idx * 1.1;
    renderFrame(0.016, true);
  };

  function lumColor(lum, tint) {
    const l = Math.max(0, Math.min(1, lum));
    if (tint === "emerald") {
      if (l > 0.8) return "#6ee7b7";
      if (l > 0.55) return "#10b981";
      if (l > 0.3) return "#0b875e";
      return "#07533b";
    }
    if (tint === "brass") {
      if (l > 0.78) return "#f3c782";
      if (l > 0.5) return "#d99b52";
      if (l > 0.25) return "#9d6d34";
      return "#61411d";
    }
    if (tint === "dupe") {
      if (l > 0.72) return "#fca5a5";
      if (l > 0.45) return "#e07a5f";
      return "#8d4736";
    }
    if (tint === "dim") {
      if (l > 0.65) return "#535862";
      if (l > 0.35) return "#363a42";
      return "#23262c";
    }
    // Neutral anodized metal
    if (l > 0.82) return "#f0efe9";
    if (l > 0.62) return "#c7c8cc";
    if (l > 0.42) return "#8d9199";
    if (l > 0.22) return "#585c66";
    return "#32353d";
  }

  function updateHUD(progress) {
    if (progressBarEl) {
      progressBarEl.style.width = `${Math.round(progress * 100)}%`;
      progressBarEl.style.background = stage === 1 ? "var(--brass)" : "var(--accent)";
    }
    if (metricLeftEl && metricRightEl) {
      if (stage === 0) {
        const files = Math.floor(12400 + progress * 412800).toLocaleString("en-US");
        const rate = Math.floor(62 + Math.sin(globalTime * 4.5) * 9 + progress * 22);
        metricLeftEl.textContent = `INDEXING ${files} ENTRIES`;
        metricRightEl.textContent = `${rate}k entries/s · read-only`;
      } else if (stage === 1) {
        const gb = (progress * 27.1).toFixed(1);
        const kinds = Math.max(1, Math.round(progress * 25));
        metricLeftEl.textContent = `FLAGGED ${gb} GB RECLAIMABLE`;
        metricRightEl.textContent = `${kinds}/25 cache kinds`;
      } else if (stage === 2) {
        const freed = (progress * 27.1).toFixed(1);
        const left = (27.1 - progress * 27.1).toFixed(1);
        metricLeftEl.textContent = `FREED ${freed} GB → TRASH`;
        metricRightEl.textContent = `${left} GB remaining`;
      } else {
        const verified = Math.round(progress * 100);
        metricLeftEl.textContent = `BLAKE3 VERIFIED ${verified}%`;
        metricRightEl.textContent = `27.1 GB reclaimed · clean`;
      }
    }
    if (statusDotEl) {
      statusDotEl.classList.toggle("brass", stage === 1);
      statusDotEl.classList.toggle("paused", paused);
    }
  }

  function renderFrame(dt, staticOnly) {
    const dur = STAGES[stage].duration;
    const progress = Math.min(1, Math.max(0, stageTime / dur));

    if (!staticOnly) {
      if (!dragging) {
        // Gentle breathing sway around home angle
        targetYaw = homeYaw + Math.sin(globalTime * 0.28) * 0.26;
        targetPitch = homePitch + Math.sin(globalTime * 0.2) * 0.05;
      }
      yaw += (targetYaw - yaw) * Math.min(1, dt * 6);
      pitch += (targetPitch - pitch) * Math.min(1, dt * 6);
    }

    const cosY = Math.cos(yaw);
    const sinY = Math.sin(yaw);
    const cosP = Math.cos(pitch);
    const sinP = Math.sin(pitch);

    const scale = Math.min(cssW * 0.215, cssH * 0.38);
    const cx = cssW * 0.47;
    const cy = cssH * 0.50;

    clearBuffers();

    // Normalized sweep beam angle in [0, 2PI]
    const sweepAngle =
      stage === 0
        ? (progress * Math.PI * 2.2) % (Math.PI * 2)
        : stage === 2
        ? ((1 - progress) * Math.PI * 2.4 + Math.PI * 2) % (Math.PI * 2)
        : (globalTime * 0.85) % (Math.PI * 2);

    const spinOffset = globalTime * (stage === 0 ? 0.55 : stage === 2 ? 0.35 : 0.16);

    // 1. Render subtle floor grid shadow ring beneath bottom platter
    const floorY = PLATTER_Y[0] - 0.34;
    for (let a = 0; a < 56; a++) {
      const ang = (a / 56) * Math.PI * 2;
      const fx = Math.cos(ang) * (OUTER_R + 0.08);
      const fz = Math.sin(ang) * (OUTER_R + 0.08);
      plot(fx, floorY, fz, a % 2 === 0 ? "·" : " ", "#1e2228", cosY, sinY, cosP, sinP, scale, cx, cy);
    }

    // Light vector (upper-front-right)
    const lx = 0.52;
    const ly = 0.78;
    const lz = 0.34;

    // 2. Render 3 stacked platters (top face + cylindrical outer rim)
    for (let p = 0; p < PLATTERS; p++) {
      const py = PLATTER_Y[p];
      const rimThickness = 0.13;

      // Top face sectors
      for (let r = 0; r < TRACKS; r++) {
        const rn = r / (TRACKS - 1);
        const radius = INNER_R + rn * (OUTER_R - INNER_R);
        const ringSamples = Math.max(40, Math.round(SECTORS * (0.9 + rn * 1.45)));

        for (let i = 0; i < ringSamples; i++) {
          const angLocal = (i / ringSamples) * Math.PI * 2;
          const s = Math.floor((angLocal / (Math.PI * 2)) * SECTORS) % SECTORS;
          const ang = angLocal + spinOffset;

          const cType = cellType[idxCell(p, r, s)];
          const jitter = cellJitter[idxCell(p, r, s)];

          // Angular delta from active sweep beam
          let dAng = Math.abs((((angLocal - sweepAngle) % (Math.PI * 2)) + Math.PI * 3) % (Math.PI * 2) - Math.PI);
          const nearBeam = dAng < 0.24;
          const onBeam = dAng < 0.085;

          let yOffset = 0;
          let tint = "metal";
          let ch = ".";
          let lum = 0.45 + Math.cos(ang - 0.6) * 0.22 + (1 - rn) * 0.18;

          if (stage === 0) {
            // SCAN: sweep reveals unindexed -> mapped emerald/metal
            const scanned = angLocal / (Math.PI * 2) <= progress * 1.12 || p === 0 && progress > 0.75;
            if (onBeam) {
              ch = "@";
              tint = "emerald";
              lum = 0.95;
              yOffset = 0.03;
            } else if (nearBeam) {
              ch = "*";
              tint = "emerald";
              lum = 0.72;
            } else if (scanned) {
              tint = cType === 1 ? "metal" : "metal";
              ch = RAMP_SURFACE[Math.min(RAMP_SURFACE.length - 1, Math.floor(lum * 7 + (r % 2)))];
            } else {
              tint = "dim";
              ch = jitter > 0.65 ? ":" : ".";
              lum = 0.35;
            }
          } else if (stage === 1) {
            // JUNK: flagged junk clusters rise in 3D brass/amber, duplicates glow coral
            const reveal = Math.min(1, Math.max(0, (progress * 1.45) - (r * 0.05 + jitter * 0.25)));
            if (cType === 1 && reveal > 0.15) {
              tint = "brass";
              yOffset = reveal * (0.09 + jitter * 0.13);
              ch = RAMP_JUNK[Math.floor(reveal * 3.9)];
              lum = 0.55 + reveal * 0.42;
            } else if (cType === 2 && reveal > 0.25) {
              tint = "dupe";
              yOffset = reveal * (0.07 + jitter * 0.08);
              ch = "#";
              lum = 0.52 + reveal * 0.35;
            } else if (onBeam) {
              tint = "brass";
              ch = "+";
              lum = 0.82;
            } else {
              tint = "dim";
              ch = RAMP_SURFACE[Math.min(4, Math.floor(lum * 4.5))];
              lum = 0.42;
            }
          } else if (stage === 2) {
            // CLEAN: wave clears junk & duplicates into particles, surface turns emerald clean
            const cleanWave = (r / TRACKS) * 0.25 + (angLocal / (Math.PI * 2)) * 0.75;
            const cleaned = cleanWave <= progress * 1.08;
            if ((cType === 1 || cType === 2) && !cleaned) {
              tint = cType === 1 ? "brass" : "dupe";
              yOffset = 0.1 + jitter * 0.1;
              ch = cType === 1 ? "@" : "#";
              lum = 0.75;
            } else if ((cType === 1 || cType === 2) && Math.abs(cleanWave - progress) < 0.06) {
              tint = "emerald";
              ch = "*";
              lum = 0.95;
              yOffset = 0.05;
              if (!staticOnly && Math.random() < 0.28) {
                spawnParticle(
                  Math.cos(ang) * radius,
                  py + 0.08,
                  Math.sin(ang) * radius,
                  cType === 1 ? "#d99b52" : "#10b981"
                );
              }
            } else if (onBeam) {
              tint = "emerald";
              ch = "@";
              lum = 0.95;
              yOffset = 0.025;
            } else if (cleaned) {
              tint = "emerald";
              ch = RAMP_CLEAN[Math.min(RAMP_CLEAN.length - 1, Math.floor(lum * 4.2))];
              lum = 0.48 + lum * 0.3;
            } else {
              tint = "metal";
              ch = RAMP_SURFACE[Math.min(6, Math.floor(lum * 5.5))];
            }
          } else {
            // VAULT: calm, verified lattice with pulsing ring
            const pulse = Math.sin(globalTime * 2.2 - rn * 5.0);
            if (pulse > 0.72) {
              tint = "emerald";
              ch = "+";
              lum = 0.85;
            } else if (r === TRACKS - 1 || r === 0) {
              tint = "emerald";
              ch = "=";
              lum = 0.65;
            } else {
              tint = pulse > 0.15 ? "emerald" : "metal";
              ch = RAMP_SURFACE[Math.min(6, Math.floor(lum * 5.2))];
              lum = 0.42 + (pulse > 0.15 ? 0.24 : 0.08);
            }
          }

          // Subtle bevel on outer ring edge
          if (r === TRACKS - 1 && stage !== 1 && !onBeam) {
            ch = "=";
            lum = Math.max(lum, 0.68);
          }

          const x = Math.cos(ang) * radius;
          const z = Math.sin(ang) * radius;
          plot(x, py + yOffset, z, ch, lumColor(lum, tint), cosY, sinY, cosP, sinP, scale, cx, cy);
        }
      }

      // Cylindrical outer rim
      const rimSteps = 140;
      for (let i = 0; i < rimSteps; i++) {
        const ang = (i / rimSteps) * Math.PI * 2 + spinOffset;
        const nx = Math.cos(ang);
        const nz = Math.sin(ang);
        const dot = Math.max(0.12, nx * lx + nz * lz);
        const rimCh = RAMP_RIM[Math.min(RAMP_RIM.length - 1, Math.floor(dot * (RAMP_RIM.length - 1)))];
        const rimTint = p === PLATTERS - 1 && stage === 3 ? "emerald" : "metal";
        for (let k = 0; k < 2; k++) {
          const ry = py - k * rimThickness;
          plot(nx * OUTER_R, ry, nz * OUTER_R, rimCh, lumColor(dot * 0.95, rimTint), cosY, sinY, cosP, sinP, scale, cx, cy);
        }
      }
    }

    // 3. Central spindle column
    const spindleTop = PLATTER_Y[PLATTERS - 1] + 0.22;
    const spindleBot = PLATTER_Y[0] - 0.16;
    for (let y = spindleBot; y <= spindleTop; y += 0.08) {
      for (let i = 0; i < 20; i++) {
        const ang = (i / 20) * Math.PI * 2;
        const nx = Math.cos(ang);
        const nz = Math.sin(ang);
        const dot = Math.max(0.2, nx * lx + nz * lz + 0.15);
        plot(nx * 0.26, y, nz * 0.26, dot > 0.65 ? "#" : "=", lumColor(dot, "metal"), cosY, sinY, cosP, sinP, scale, cx, cy);
      }
    }
    // Top cap LED dot on spindle
    plot(0, spindleTop + 0.04, 0, "●", stage === 1 ? "#f3c782" : "#34d399", cosY, sinY, cosP, sinP, scale, cx, cy);

    // 4. Actuator read/write arm reaching over top platter
    const armAngle = -0.35 + Math.sin(globalTime * (stage === 0 ? 2.4 : stage === 2 ? 1.8 : 0.7)) * 0.34;
    const pivotX = OUTER_R + 0.42;
    const pivotZ = 0.72;
    const armY = PLATTER_Y[PLATTERS - 1] + 0.18;
    const tipR = 0.78 + Math.sin(globalTime * 1.9) * 0.38;
    const tipX = Math.cos(armAngle) * tipR;
    const tipZ = Math.sin(armAngle) * tipR;

    // Arm base pillar
    for (let y = PLATTER_Y[0] - 0.12; y <= armY + 0.04; y += 0.09) {
      plot(pivotX, y, pivotZ, "█", "#6e727a", cosY, sinY, cosP, sinP, scale, cx, cy);
    }
    // Arm boom segments
    for (let t = 0; t <= 1; t += 0.04) {
      const ax = pivotX + (tipX - pivotX) * t;
      const az = pivotZ + (tipZ - pivotZ) * t;
      plot(ax, armY, az, t > 0.88 ? "=" : "-", t > 0.88 ? "#6ee7b7" : "#dcdcd8", cosY, sinY, cosP, sinP, scale, cx, cy);
    }
    // Glowing read/sweep head at tip
    plot(tipX, armY - 0.06, tipZ, "@", stage === 1 ? "#f3c782" : "#34d399", cosY, sinY, cosP, sinP, scale, cx, cy);
    plot(tipX, PLATTER_Y[PLATTERS - 1] + 0.04, tipZ, "↓", stage === 1 ? "#d99b52" : "#10b981", cosY, sinY, cosP, sinP, scale, cx, cy);

    // 5. Cleanup particles drifting upward
    for (let i = particles.length - 1; i >= 0; i--) {
      const pt = particles[i];
      if (!staticOnly) {
        pt.x += pt.vx * dt;
        pt.y += pt.vy * dt;
        pt.z += pt.vz * dt;
        pt.life -= pt.decay * dt;
        if (pt.life <= 0) {
          particles.splice(i, 1);
          continue;
        }
      }
      const alphaColor = pt.life > 0.55 ? pt.color : "#3b424c";
      plot(pt.x, pt.y, pt.z, pt.ch, alphaColor, cosY, sinY, cosP, sinP, scale, cx, cy);
    }

    // Draw ASCII buffer to canvas
    ctx.fillStyle = "#0e0f11";
    ctx.fillRect(0, 0, cssW, cssH);

    // Subtle radial vignette behind disk center
    const grad = ctx.createRadialGradient(cx, cy, scale * 0.12, cx, cy, scale * 1.45);
    grad.addColorStop(0, stage === 1 ? "rgba(217, 155, 82, 0.085)" : "rgba(16, 185, 129, 0.08)");
    grad.addColorStop(1, "rgba(14, 15, 17, 0)");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, cssW, cssH);

    for (let r = 0; r < rows; r++) {
      const py = (r + 0.5) * charH;
      const rowOff = r * cols;
      for (let c = 0; c < cols; c++) {
        const ch = chbuf[rowOff + c];
        if (ch === " ") continue;
        ctx.fillStyle = clbuf[rowOff + c];
        ctx.fillText(ch, (c + 0.5) * charW, py);
      }
    }

    updateHUD(progress);
  }

  function loop(ts) {
    if (!lastTs) lastTs = ts;
    const dt = Math.min(0.05, (ts - lastTs) / 1000);
    lastTs = ts;

    if (!paused) {
      globalTime += dt;
      stageTime += dt * 1000;
      if (autoCycle && stageTime >= STAGES[stage].duration) {
        stage = (stage + 1) % STAGES.length;
        stageTime = 0;
        if (readoutEl) readoutEl.textContent = STAGES[stage].readout;
        if (captionEl) captionEl.textContent = STAGES[stage].caption;
        tabs.forEach((tab, i) => {
          tab.classList.toggle("active", i === stage);
          tab.setAttribute("aria-selected", i === stage ? "true" : "false");
        });
      }
    }

    renderFrame(dt, false);
    if (!reduced) {
      requestAnimationFrame(loop);
    }
  }

  // Event bindings
  tabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      setStage(Number(tab.getAttribute("data-stage")), true);
      autoCycle = true; // Resume cycle after user jumps so animation stays alive
    });
  });

  canvas.addEventListener("pointerdown", (e) => {
    dragging = true;
    lastPointerX = e.clientX;
    lastPointerY = e.clientY;
    canvas.setPointerCapture(e.pointerId);
    canvas.classList.add("dragging");
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const dx = e.clientX - lastPointerX;
    const dy = e.clientY - lastPointerY;
    lastPointerX = e.clientX;
    lastPointerY = e.clientY;
    targetYaw += dx * 0.009;
    targetPitch = Math.max(0.28, Math.min(1.22, targetPitch + dy * 0.007));
  });

  function endDrag() {
    dragging = false;
    canvas.classList.remove("dragging");
  }
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);

  document.addEventListener("keydown", (e) => {
    if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA")) return;
    if (e.key === "ArrowRight") setStage(stage + 1, true);
    if (e.key === "ArrowLeft") setStage(stage - 1, true);
    if (e.key === " ") {
      paused = !paused;
      if (statusDotEl) statusDotEl.classList.toggle("paused", paused);
    }
  });

  window.addEventListener("resize", () => {
    resize();
    renderFrame(0.016, reduced);
  });

  // Initialize
  resize();
  setStage(0, false);
  if (reduced) {
    stageTime = STAGES[0].duration * 0.62;
    renderFrame(0.016, true);
  } else {
    requestAnimationFrame(loop);
  }
})();
