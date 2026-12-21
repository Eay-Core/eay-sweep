// HD 3D ASCII disk: per-character ray-caster (orthographic) over a real scene —
// three stacked platters, spindle hub, actuator pivot, arm and read head.
// Every character cell casts a ray, so surfaces are solid and the silhouette reads clearly.
(function () {
  "use strict";
  const canvas = document.getElementById("ascii-disk-canvas");
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const captionEl = document.getElementById("rig-caption");
  const readoutEl = document.getElementById("rig-readout");
  const metricLeftEl = document.getElementById("ascii-metric-left");
  const metricRightEl = document.getElementById("ascii-metric-right");
  const progressBarEl = document.getElementById("ascii-progress-bar");
  const statusDotEl = document.getElementById("ascii-status-dot");
  const tabs = Array.from(document.querySelectorAll(".rig-tab"));

  const STAGES = [
    {
      readout: "01 · SCAN — jwalk + rayon · 84k entries/s",
      caption: "Parallel scan walks folders read-only, recording sizes, file types, languages, and live peak throughput without touching disk.",
      duration: 4200,
    },
    {
      readout: "02 · JUNK — 27.1 GB flagged · 25 kinds",
      caption: "Rebuildable caches (node_modules, target/, Gradle, Xcode, Docker, Windows Temp) and BLAKE3 duplicates light up on the platter map.",
      duration: 3600,
    },
    {
      readout: "03 · CLEAN — Trash-first sweep",
      caption: "Flagged sectors dissolve into the OS Trash, every move logged in history.json for 1-click non-overwriting Undo.",
      duration: 4200,
    },
    {
      readout: "04 · VAULT — S3 / WebDAV verified",
      caption: "Cold archives are checksum-verified before offload; the disk settles back into a clean, healthy state.",
      duration: 3400,
    },
  ];

  // ---------- Palette ----------
  const RAMP = " .,:-~=+*o#%&@";
  const RL = RAMP.length - 1;
  const LEVELS = 16;
  const T_METAL = 0, T_EM = 1, T_BRASS = 2, T_CORAL = 3, T_DIM = 4;
  const PAL_DEF = [
    [[38, 41, 48], [248, 247, 242]], // metal
    [[6, 52, 37], [190, 255, 228]], // emerald
    [[64, 42, 18], [255, 224, 165]], // brass
    [[74, 31, 25], [255, 194, 176]], // coral
    [[26, 28, 33], [104, 109, 120]], // dim
  ];
  const PALETTE = [];
  for (const [a, b] of PAL_DEF) {
    for (let i = 0; i < LEVELS; i++) {
      const k = Math.pow(i / (LEVELS - 1), 0.85);
      PALETTE.push(
        `rgb(${Math.round(a[0] + (b[0] - a[0]) * k)},${Math.round(a[1] + (b[1] - a[1]) * k)},${Math.round(a[2] + (b[2] - a[2]) * k)})`
      );
    }
  }

  // ---------- Scene ----------
  const R = 1.5;
  const INNER = 0.3;
  const THICK = 0.07;
  const PY = [-0.36, -0.13, 0.1]; // top surface Y of each platter
  const TOP = PY[2];
  const TRACKS = 16;
  const SECTORS = 64;
  const SPINDLE_R = 0.24;
  const BASE_Y = -0.3;
  const PIVOT_X = 1.75;
  const PIVOT_Z = -0.95;
  const PIVOT_R = 0.17;
  const ARM_L = 1.75;
  const ARM_BASE = Math.atan2(-PIVOT_Z, -PIVOT_X);
  const TWO_PI = Math.PI * 2;

  function hash(a, b, c) {
    const n = Math.sin(a * 127.1 + b * 311.7 + c * 74.7) * 43758.5453;
    return n - Math.floor(n);
  }

  // 0 = healthy, 1 = junk, 2 = duplicate
  const cellType = new Uint8Array(3 * TRACKS * SECTORS);
  const cellJit = new Float32Array(3 * TRACKS * SECTORS);
  for (let p = 0; p < 3; p++) {
    for (let r = 0; r < TRACKS; r++) {
      for (let s = 0; s < SECTORS; s++) {
        const i = (p * TRACKS + r) * SECTORS + s;
        const ang = (s / SECTORS) * TWO_PI;
        const n = hash(p * 3.1, r * 1.7, s * 2.3);
        const ca = Math.sin(ang * 3 + p * 2.1 + r * 0.42);
        const cb = Math.cos(ang * 2 - p * 1.4 - r * 0.33);
        let t = 0;
        if (r >= 2 && r <= TRACKS - 2) {
          if (ca > 0.6 && n > 0.3) t = 1;
          else if (cb > 0.74 && n > 0.42) t = 2;
        }
        cellType[i] = t;
        cellJit[i] = n;
      }
    }
  }

  // ---------- State ----------
  let stage = 0;
  let stageTime = 0;
  let globalTime = 0;
  let lastTs = 0;
  let autoCycle = true;
  let paused = false;

  const homeYaw = 0.62;
  const homePitch = 0.56;
  let yaw = homeYaw, pitch = homePitch, targetYaw = homeYaw, targetPitch = homePitch;
  let dragging = false, lastPX = 0, lastPY = 0, userYawOffset = 0;

  const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  const particles = [];

  // ---------- Canvas grid ----------
  let cssW = 600, cssH = 460, cols = 140, rows = 60, cw = 4, ch = 7.5, dpr = 1;
  let charBuf = [], colBuf = new Int16Array(0), depthBuf = new Float32Array(0), lumBuf = new Float32Array(0), tintBuf = new Int8Array(0);
  let buckets = [];

  function resize() {
    const rect = canvas.getBoundingClientRect();
    if (rect.width < 10 || rect.height < 10) return;
    cssW = rect.width;
    cssH = rect.height;
    dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    canvas.width = Math.round(cssW * dpr);
    canvas.height = Math.round(cssH * dpr);
    const fontSize = Math.max(4.6, Math.min(5.6, cssW / 120));
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.font = `700 ${fontSize}px "IBM Plex Mono", ui-monospace, SFMono-Regular, Menlo, monospace`;
    ctx.textBaseline = "middle";
    ctx.textAlign = "center";
    cw = ctx.measureText("M").width;
    ch = fontSize * 1.16;
    cols = Math.floor(cssW / cw);
    rows = Math.floor(cssH / ch);
    const n = cols * rows;
    charBuf = new Array(n);
    colBuf = new Int16Array(n);
    depthBuf = new Float32Array(n);
    lumBuf = new Float32Array(n);
    tintBuf = new Int8Array(n);
    buckets = PALETTE.map(() => []);
  }

  // ---------- Ray intersection (writes into hit*) ----------
  let hitT, hitMat, hitNX, hitNY, hitNZ, hitX, hitY, hitZ, hitP;

  function cylinder(ox, oy, oz, dx, dy, dz, cx, cz, r, y0, y1, mat, p) {
    // top cap (camera always looks downward)
    if (dy < 0) {
      const t = (y1 - oy) / dy;
      if (t > 0 && t < hitT) {
        const x = ox + dx * t - cx, z = oz + dz * t - cz;
        if (x * x + z * z <= r * r) {
          hitT = t; hitMat = mat; hitP = p;
          hitNX = 0; hitNY = 1; hitNZ = 0;
          hitX = x + cx; hitY = y1; hitZ = z + cz;
        }
      }
    }
    // side wall
    const lx = ox - cx, lz = oz - cz;
    const a = dx * dx + dz * dz;
    const b = 2 * (lx * dx + lz * dz);
    const c = lx * lx + lz * lz - r * r;
    const disc = b * b - 4 * a * c;
    if (disc < 0) return;
    const t = (-b - Math.sqrt(disc)) / (2 * a);
    if (t <= 0 || t >= hitT) return;
    const y = oy + dy * t;
    if (y < y0 || y > y1) return;
    const x = lx + dx * t, z = lz + dz * t;
    hitT = t; hitMat = mat + 1; hitP = p;
    hitNX = x / r; hitNY = 0; hitNZ = z / r;
    hitX = x + cx; hitY = y; hitZ = z + cz;
  }

  function box(ox, oy, oz, dx, dy, dz, px, pz, ca, sa, x0, x1, y0, y1, z0, z1, mat) {
    // transform ray into arm-local frame (rotation about Y by angle with cos=ca, sin=sa)
    const rx = ox - px, rz = oz - pz;
    const lox = rx * ca + rz * sa, loz = -rx * sa + rz * ca;
    const ldx = dx * ca + dz * sa, ldz = -dx * sa + dz * ca;
    let tmin = -1e9, tmax = 1e9, axis = 0, sign = 0;
    // X slab
    {
      const inv = 1 / ldx;
      let t1 = (x0 - lox) * inv, t2 = (x1 - lox) * inv, s = -1;
      if (t1 > t2) { const tt = t1; t1 = t2; t2 = tt; s = 1; }
      if (t1 > tmin) { tmin = t1; axis = 0; sign = s; }
      if (t2 < tmax) tmax = t2;
    }
    {
      const inv = 1 / dy;
      let t1 = (y0 - oy) * inv, t2 = (y1 - oy) * inv, s = -1;
      if (t1 > t2) { const tt = t1; t1 = t2; t2 = tt; s = 1; }
      if (t1 > tmin) { tmin = t1; axis = 1; sign = s; }
      if (t2 < tmax) tmax = t2;
    }
    {
      const inv = 1 / ldz;
      let t1 = (z0 - loz) * inv, t2 = (z1 - loz) * inv, s = -1;
      if (t1 > t2) { const tt = t1; t1 = t2; t2 = tt; s = 1; }
      if (t1 > tmin) { tmin = t1; axis = 2; sign = s; }
      if (t2 < tmax) tmax = t2;
    }
    if (tmax < tmin || tmin <= 0 || tmin >= hitT) return;
    let nlx = 0, nly = 0, nlz = 0;
    if (axis === 0) nlx = sign; else if (axis === 1) nly = sign; else nlz = sign;
    hitT = tmin; hitMat = mat; hitP = 0;
    hitNX = nlx * ca - nlz * sa; hitNY = nly; hitNZ = nlx * sa + nlz * ca;
    hitX = ox + dx * tmin; hitY = oy + dy * tmin; hitZ = oz + dz * tmin;
  }

  // Materials
  const M_PLATTER_TOP = 1, M_PLATTER_RIM = 2, M_SPINDLE_TOP = 3, M_SPINDLE_SIDE = 4;
  const M_PIVOT_TOP = 5, M_PIVOT_SIDE = 6, M_ARM = 7, M_HEAD = 8, M_BASE_TOP = 9, M_BASE_SIDE = 10;

  // ---------- Frame ----------
  function angDist(a, b) {
    let d = (a - b) % TWO_PI;
    if (d < -Math.PI) d += TWO_PI;
    if (d > Math.PI) d -= TWO_PI;
    return d;
  }

  function setStage(idx, fromUser) {
    stage = (idx + STAGES.length) % STAGES.length;
    stageTime = 0;
    if (fromUser) autoCycle = true;
    if (readoutEl) readoutEl.textContent = STAGES[stage].readout;
    if (captionEl) captionEl.textContent = STAGES[stage].caption;
    tabs.forEach((tab, i) => {
      tab.classList.toggle("active", i === stage);
      tab.setAttribute("aria-selected", i === stage ? "true" : "false");
    });
    if (reduced) {
      stageTime = STAGES[stage].duration * 0.6;
      render(0, true);
    }
  }

  window.__eayAsciiSetStage = (idx, progress) => {
    setStage(idx, true);
    stageTime = (progress ?? 0.55) * STAGES[stage].duration;
    globalTime = 2.4 + idx * 1.1;
    render(0.016, true);
  };

  function updateHUD(progress) {
    if (progressBarEl) {
      progressBarEl.style.width = `${Math.round(progress * 100)}%`;
      progressBarEl.style.background = stage === 1 ? "var(--brass)" : "var(--accent)";
    }
    if (metricLeftEl && metricRightEl) {
      if (stage === 0) {
        metricLeftEl.textContent = `INDEXING ${Math.floor(12400 + progress * 412800).toLocaleString("en-US")} ENTRIES`;
        metricRightEl.textContent = `${Math.floor(62 + Math.sin(globalTime * 4.5) * 9 + progress * 22)}k entries/s · read-only`;
      } else if (stage === 1) {
        metricLeftEl.textContent = `FLAGGED ${(progress * 27.1).toFixed(1)} GB RECLAIMABLE`;
        metricRightEl.textContent = `${Math.max(1, Math.round(progress * 25))}/25 cache kinds`;
      } else if (stage === 2) {
        metricLeftEl.textContent = `FREED ${(progress * 27.1).toFixed(1)} GB → TRASH`;
        metricRightEl.textContent = `${(27.1 - progress * 27.1).toFixed(1)} GB remaining`;
      } else {
        metricLeftEl.textContent = `BLAKE3 VERIFIED ${Math.round(progress * 100)}%`;
        metricRightEl.textContent = "27.1 GB reclaimed · clean";
      }
    }
    if (statusDotEl) {
      statusDotEl.classList.toggle("brass", stage === 1);
      statusDotEl.classList.toggle("paused", paused);
    }
  }

  function render(dt, staticOnly) {
    const progress = Math.min(1, Math.max(0, stageTime / STAGES[stage].duration));

    if (!staticOnly) {
      if (!dragging) {
        targetYaw = homeYaw + userYawOffset + Math.sin(globalTime * 0.25) * 0.22;
        targetPitch = homePitch + Math.sin(globalTime * 0.18) * 0.04;
      }
      const k = Math.min(1, dt * 5);
      yaw += (targetYaw - yaw) * k;
      pitch += (targetPitch - pitch) * k;
    }

    // Camera basis (orthographic)
    const cp = Math.cos(pitch), sp = Math.sin(pitch);
    const cX = Math.sin(yaw) * cp, cY = sp, cZ = Math.cos(yaw) * cp; // towards camera
    const fX = -cX, fY = -cY, fZ = -cZ;
    let rX = cZ, rZ = -cX;
    const rl = Math.hypot(rX, rZ);
    rX /= rl; rZ /= rl;
    const uX = -rZ * fY, uY = rZ * fX - rX * fZ, uZ = rX * fY; // up = right × forward

    // Light & half-vector
    let lX = -0.45, lY = 0.82, lZ = 0.36;
    const ll = Math.hypot(lX, lY, lZ);
    lX /= ll; lY /= ll; lZ /= ll;
    let hX = lX + cX, hY = lY + cY, hZ = lZ + cZ;
    const hl = Math.hypot(hX, hY, hZ);
    hX /= hl; hY /= hl; hZ /= hl;
    const sheenAng = Math.atan2(cZ, cX) + Math.PI / 2;

    const scale = Math.min(cssW / 4.6, cssH / 3.4);
    const TX = 0.25, TY = -0.05, TZ = -0.05;

    // Animated parts
    const spin = globalTime * (stage === 0 ? 0.9 : stage === 2 ? 0.6 : 0.25);
    const sweepAng = stage === 0 ? globalTime * 2.6 : globalTime * 1.2;
    const swing = 0.5 + 0.5 * Math.sin(globalTime * (stage === 0 ? 2.2 : stage === 2 ? 1.6 : 0.7));
    const armA = ARM_BASE - (0.3 + 0.4 * swing);
    const aCos = Math.cos(armA), aSin = Math.sin(armA);

    for (const b of buckets) b.length = 0;

    const halfW = cssW / 2, halfH = cssH / 2;
    const spawnBudget = staticOnly ? 0 : 6;
    let spawned = 0;

    for (let row = 0; row < rows; row++) {
      const v = (halfH - (row + 0.5) * ch) / scale;
      for (let col = 0; col < cols; col++) {
        const u = ((col + 0.5) * cw - halfW) / scale;
        const ox = TX + rX * u + uX * v + cX * 20;
        const oy = TY + uY * v + cY * 20;
        const oz = TZ + rZ * u + uZ * v + cZ * 20;
        const idx = row * cols + col;

        hitT = 1e9; hitMat = 0;
        // base deck
        for (let p = 0; p < 3; p++) {
          cylinder(ox, oy, oz, fX, fY, fZ, 0, 0, R, PY[p] - THICK, PY[p], M_PLATTER_TOP, p);
        }
        cylinder(ox, oy, oz, fX, fY, fZ, 0, 0, SPINDLE_R, BASE_Y, TOP + 0.06, M_SPINDLE_TOP, 0);
        cylinder(ox, oy, oz, fX, fY, fZ, PIVOT_X, PIVOT_Z, PIVOT_R, BASE_Y, TOP + 0.15, M_PIVOT_TOP, 0);
        box(ox, oy, oz, fX, fY, fZ, PIVOT_X, PIVOT_Z, aCos, aSin, -0.12, ARM_L, TOP + 0.08, TOP + 0.13, -0.08, 0.08, M_ARM);
        box(ox, oy, oz, fX, fY, fZ, PIVOT_X, PIVOT_Z, aCos, aSin, ARM_L - 0.14, ARM_L + 0.03, TOP + 0.01, TOP + 0.08, -0.06, 0.06, M_HEAD);

        if (hitMat === 0) {
          depthBuf[idx] = 1e9;
          colBuf[idx] = -1;
          continue;
        }

        const diff = Math.max(0, hitNX * lX + hitNY * lY + hitNZ * lZ);
        const spec = Math.pow(Math.max(0, hitNX * hX + hitNY * hY + hitNZ * hZ), 28);
        let lum = 0.14 + 0.5 * diff + 0.45 * spec;
        let tint = T_METAL;

        if (hitMat === M_PLATTER_TOP) {
          const r = Math.hypot(hitX, hitZ);
          const ang = Math.atan2(hitZ, hitX);
          let local = (ang - spin) % TWO_PI;
          if (local < 0) local += TWO_PI;
          const frac = local / TWO_PI;
          const rn = Math.min(1, Math.max(0, (r - INNER) / (R - INNER)));
          const tr = Math.min(TRACKS - 1, Math.floor(rn * TRACKS));
          const s = Math.floor(frac * SECTORS) % SECTORS;
          const ci = (hitP * TRACKS + tr) * SECTORS + s;
          const type = cellType[ci];
          const jit = cellJit[ci];

          // brushed platter: anisotropic radial sheen + concentric grooves
          const sheen = Math.pow(Math.abs(Math.cos(ang - sheenAng)), 4);
          const tf = rn * TRACKS - Math.floor(rn * TRACKS);
          lum = (0.3 + 0.18 * diff + 0.4 * sheen) * (tf < 0.12 ? 0.72 : 1);
          if (rn > 0.965) lum = Math.max(lum, 0.78);
          if (r < INNER + 0.04) lum *= 0.6;
          // occlusion from platter above
          if (hitP < 2) { lum *= 0.38; if (tint === T_METAL) tint = T_DIM; }

          const dA = angDist(ang, sweepAng);
          if (stage === 0) {
            const scanned = frac <= progress * 1.04 || progress > 0.97;
            if (dA > -0.04 && dA < 0.05 && rn > 0.02) {
              tint = T_EM; lum = 1;
            } else if (dA < 0 && dA > -0.9) {
              tint = T_EM; lum = Math.max(lum * 0.6, 0.85 * (1 + dA / 0.9));
            } else if (!scanned) {
              tint = T_DIM; lum = lum * 0.9;
            }
          } else if (stage === 1) {
            const reveal = Math.min(1, Math.max(0, progress * 1.5 - (rn * 0.25 + jit * 0.25)));
            if (type === 1 && reveal > 0.05) {
              tint = T_BRASS; lum = 0.45 + 0.5 * reveal * (0.7 + 0.3 * jit);
            } else if (type === 2 && reveal > 0.15) {
              tint = T_CORAL; lum = 0.42 + 0.45 * reveal;
            } else {
              lum *= 0.72;
            }
          } else if (stage === 2) {
            const wave = rn * 0.22 + frac * 0.78;
            const cleaned = wave <= progress * 1.06;
            if (type !== 0) {
              if (!cleaned) {
                tint = type === 1 ? T_BRASS : T_CORAL; lum = 0.72 + 0.2 * jit;
              } else if (progress * 1.06 - wave < 0.05) {
                tint = T_EM; lum = 1;
                if (hitP === 2 && spawned < spawnBudget && Math.random() < 0.08) {
                  spawned++;
                  particles.push({
                    x: hitX, y: hitY + 0.02, z: hitZ,
                    vx: (Math.random() - 0.5) * 0.3, vy: 0.7 + Math.random() * 0.8, vz: (Math.random() - 0.5) * 0.3,
                    life: 1, decay: 0.7 + Math.random() * 0.6, brass: type === 1,
                  });
                }
              } else {
                tint = T_EM; lum = 0.35 + 0.25 * lum;
              }
            }
          } else {
            const pulse = Math.sin(globalTime * 2.4 - rn * 7);
            if (pulse > 0.82) { tint = T_EM; lum = 0.55 + 0.4 * (pulse - 0.82) / 0.18; }
          }
        } else if (hitMat === M_PLATTER_RIM) {
          lum = 0.16 + 0.55 * diff + 0.55 * spec;
          if (hitP < 2) lum *= 0.85;
          if (stage === 3 && hitP === 2) tint = T_EM;
        } else if (hitMat === M_SPINDLE_TOP) {
          const r = Math.hypot(hitX, hitZ);
          lum = r < 0.1 ? 0.55 : 0.82 + 0.1 * Math.cos(r * 60);
          if (r < 0.05) { tint = stage === 1 ? T_BRASS : T_EM; lum = 1; }
        } else if (hitMat === M_SPINDLE_SIDE) {
          lum = 0.2 + 0.55 * diff + 0.5 * spec;
        } else if (hitMat === M_PIVOT_TOP) {
          lum = 0.8;
        } else if (hitMat === M_PIVOT_SIDE) {
          lum = 0.25 + 0.5 * diff + 0.4 * spec;
        } else if (hitMat === M_ARM) {
          lum = hitNY > 0.5 ? 0.95 : 0.35 + 0.5 * diff + 0.4 * spec;
        } else if (hitMat === M_HEAD) {
          tint = stage === 1 ? T_BRASS : T_EM;
          lum = 0.75 + 0.25 * diff;
        } else if (hitMat === M_BASE_TOP) {
          tint = T_DIM;
          // faint machined grid on the deck
          const gx = Math.abs((hitX * 4) % 1), gz = Math.abs((hitZ * 4) % 1);
          lum = hitNY > 0.5 ? (gx < 0.08 || gz < 0.08 ? 0.62 : 0.34) : 0.22 + 0.4 * diff;
        }

        if (hitP < 2 && hitMat === M_PLATTER_TOP && tint !== T_DIM) lum *= 1; // stage tints keep colour
        lumBuf[idx] = Math.min(1, Math.max(0.16, lum));
        tintBuf[idx] = tint;
        colBuf[idx] = 0;
        depthBuf[idx] = hitT;
      }
    }

    // Contour pass: brighten silhouettes and depth breaks so the form reads crisply
    for (let row = 0; row < rows; row++) {
      for (let col = 0; col < cols; col++) {
        const idx = row * cols + col;
        if (colBuf[idx] === -1) continue;
        const d = depthBuf[idx];
        let edge = false;
        if (col + 1 < cols && (colBuf[idx + 1] === -1 || Math.abs(depthBuf[idx + 1] - d) > 0.22)) edge = true;
        else if (col > 0 && (colBuf[idx - 1] === -1 || Math.abs(depthBuf[idx - 1] - d) > 0.22)) edge = true;
        else if (row + 1 < rows && (colBuf[idx + cols] === -1 || Math.abs(depthBuf[idx + cols] - d) > 0.22)) edge = true;
        else if (row > 0 && (colBuf[idx - cols] === -1 || Math.abs(depthBuf[idx - cols] - d) > 0.22)) edge = true;
        let lum = lumBuf[idx];
        let tint = tintBuf[idx];
        if (edge) {
          // only the nearer side of a depth break gets the outline
          lum = Math.max(lum, 0.8);
          if (tint === T_DIM) tint = T_METAL;
        }
        const level = Math.min(LEVELS - 1, Math.floor(lum * LEVELS));
        const ci = tint * LEVELS + level;
        charBuf[idx] = RAMP[Math.max(1, Math.round(lum * RL))];
        colBuf[idx] = ci;
        buckets[ci].push(idx);
      }
    }

    // Particles (projected orthographically, depth-tested against the ray buffer)
    for (let i = particles.length - 1; i >= 0; i--) {
      const pt = particles[i];
      if (!staticOnly) {
        pt.x += pt.vx * dt; pt.y += pt.vy * dt; pt.z += pt.vz * dt;
        pt.life -= pt.decay * dt;
        if (pt.life <= 0) { particles.splice(i, 1); continue; }
      }
      const px = pt.x - TX, py = pt.y - TY, pz = pt.z - TZ;
      const su = px * rX + pz * rZ;
      const sv = px * uX + py * uY + pz * uZ;
      const col = Math.floor((su * scale + halfW) / cw);
      const row = Math.floor((halfH - sv * scale) / ch);
      if (col < 0 || col >= cols || row < 0 || row >= rows) continue;
      const idx = row * cols + col;
      const t = 20 - (px * cX + py * cY + pz * cZ);
      if (t >= depthBuf[idx]) continue;
      const level = Math.min(LEVELS - 1, Math.floor((0.45 + 0.55 * pt.life) * LEVELS));
      const ci = (pt.brass ? T_BRASS : T_EM) * LEVELS + level;
      charBuf[idx] = pt.life > 0.6 ? "*" : pt.life > 0.3 ? "+" : ".";
      depthBuf[idx] = t;
      buckets[ci].push(idx);
      colBuf[idx] = ci;
    }

    // Draw (batched by colour)
    ctx.clearRect(0, 0, cssW, cssH);
    for (let ci = 0; ci < buckets.length; ci++) {
      const b = buckets[ci];
      if (!b.length) continue;
      ctx.fillStyle = PALETTE[ci];
      for (let j = 0; j < b.length; j++) {
        const idx = b[j];
        if (colBuf[idx] !== ci) continue; // overwritten by a particle
        const row = (idx / cols) | 0;
        const col = idx - row * cols;
        ctx.fillText(charBuf[idx], (col + 0.5) * cw, (row + 0.5) * ch);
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
      if (autoCycle && stageTime >= STAGES[stage].duration) setStage(stage + 1, false);
    }
    render(dt, false);
    requestAnimationFrame(loop);
  }

  tabs.forEach((tab) => {
    tab.addEventListener("click", () => setStage(Number(tab.getAttribute("data-stage")), true));
  });

  canvas.addEventListener("pointerdown", (e) => {
    dragging = true;
    lastPX = e.clientX;
    lastPY = e.clientY;
    canvas.setPointerCapture(e.pointerId);
    canvas.classList.add("dragging");
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!dragging) return;
    const dx = e.clientX - lastPX, dy = e.clientY - lastPY;
    lastPX = e.clientX;
    lastPY = e.clientY;
    targetYaw += dx * 0.01;
    targetPitch = Math.max(0.25, Math.min(1.3, targetPitch + dy * 0.008));
    if (reduced) { yaw = targetYaw; pitch = targetPitch; render(0, true); }
  });
  function endDrag() {
    if (!dragging) return;
    dragging = false;
    userYawOffset = targetYaw - homeYaw;
    canvas.classList.remove("dragging");
  }
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);

  document.addEventListener("keydown", (e) => {
    if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA")) return;
    if (e.key === "ArrowRight") setStage(stage + 1, true);
    if (e.key === "ArrowLeft") setStage(stage - 1, true);
    if (e.key === " " && e.target === document.body) {
      e.preventDefault();
      paused = !paused;
    }
  });

  window.addEventListener("resize", () => {
    resize();
    render(0, true);
  });

  resize();
  setStage(0, false);
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => { resize(); render(0, true); });
  }
  if (reduced) {
    stageTime = STAGES[0].duration * 0.6;
    render(0, true);
  } else {
    requestAnimationFrame(loop);
  }
})();
