// Builds the interactive isometric "Storage Sweep Rig" SVG using the Anatomy kit.
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  boxCorners,
  circleRing,
  corners,
  cylinder,
  depthOf,
  dotsSvg,
  fitProjection,
  groupSvg,
  iso,
  knurl,
  lineSvg,
  onTop,
  roundedPlan,
  slabOf,
  solidSvg,
  topTicks,
  translateAlong,
  wireSvg,
} from "/Users/yubidev/.agents/skills/anatomy/kit/iso-kit.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));

const W = 640;
const H = 400;

// World dimensions (x = left->right along rails, y = back->front, z = up)
const BASE = { x: -136, y: -62, w: 272, d: 124, r: 8 };
const BASE_H = 12;
const FOOT_H = 7;

// Four physical bays along the X axis
const BAY_X = [-90, -30, 30, 90];
const BAY_W = 46;
const BAY_D = 54;
const BAY_Y = -20;

const pts = boxCorners(BASE, 0, 88);
const P = fitProjection(pts, W, H, {
  pad: 30,
  headroom: 14,
  azimuth: 40,
  elevation: 31,
});

const staticBack = [];
const staticFront = [];

// 1. Base feet (lo, soft halo on floor)
const footCoords = corners(BASE, 16);
footCoords.sort((a, b) => depthOf([a[0], a[1], 0], P) - depthOf([b[0], b[1], 0], P));
for (const [fx, fy] of footCoords) {
  staticBack.push(
    solidSvg(cylinder(fx, fy, 9, 0, FOOT_H, P, 24, 0.8), {
      tone: "lo",
      halo: true,
    })
  );
}

// 2. Main machined baseplate with top bevel
staticBack.push(
  solidSvg(slabOf(BASE, FOOT_H, BASE_H, P, 8, 1.4), {
    tone: "mid",
    halo: true,
  })
);
const TOP_Z = FOOT_H + BASE_H;

// Inset deck groove
staticBack.push(
  lineSvg(onTop(roundedPlan({ x: BASE.x + 8, y: BASE.y + 8, w: BASE.w - 16, d: BASE.d - 16, r: 4 }, 6), TOP_Z, P, true), {
    tone: "faint",
  })
);

// Corner mounting screws (4 corners)
const screwPts = corners(BASE, 14).map(([sx, sy]) => iso([sx, sy, TOP_Z], P));
staticBack.push(dotsSvg(screwPts, { size: 1.4, tone: "hi" }));

// Front tick ruler strip along the rail
staticBack.push(
  solidSvg(
    slabOf({ x: -116, y: 40, w: 232, d: 10, r: 2 }, TOP_Z, 2.2, P, 4, 0.4),
    { tone: "lo" }
  )
);
staticBack.push(
  lineSvg(topTicks(-112, 112, 4, 5, 41.5, TOP_Z + 2.2, [2.2, 4.2, 6.2], P, "x").minor, {
    tone: "lo",
  })
);
staticBack.push(
  lineSvg(topTicks(-112, 112, 4, 5, 41.5, TOP_Z + 2.2, [2.2, 4.2, 6.2], P, "x").major, {
    tone: "mid",
  })
);

// Small brass nameplate at front-right corner
staticBack.push(
  solidSvg(slabOf({ x: 86, y: 24, w: 34, d: 12, r: 1.5 }, TOP_Z, 1.8, P, 4, 0.3), {
    tone: "hi",
  })
);
for (const ry of [27.5, 30, 32.5]) {
  staticBack.push(
    lineSvg(onTop([[91, ry], [115, ry]], TOP_Z + 1.8, P, false), { tone: "lo", free: true })
  );
}

// 3. Back structural rail posts & twin rails (drawn behind carriage)
const POST_Z = TOP_Z;
const POST_H = 54;
const RAIL_Y_BACK = -44;
const RAIL_Y_FRONT = -32;
const RAIL_Z = TOP_Z + 44;

for (const px of [-120, 120]) {
  // Post base flange
  staticBack.push(
    solidSvg(slabOf({ x: px - 7, y: -52, w: 14, d: 28, r: 3 }, POST_Z, 5, P, 4, 0.6), {
      tone: "mid",
    })
  );
  // Vertical column
  staticBack.push(
    solidSvg(slabOf({ x: px - 4, y: -49, w: 8, d: 22, r: 2 }, POST_Z + 5, POST_H - 5, P, 4, 0.5), {
      tone: "mid",
    })
  );
  // Top cap screw
  staticBack.push(
    dotsSvg([iso([px, -38, POST_Z + POST_H], P)], { size: 1.1, tone: "hi" })
  );
}

// Twin cylindrical guide rails along X
function railSlab(ry, rz, radius) {
  return slabOf({ x: -118, y: ry - radius, w: 236, d: radius * 2, r: radius * 0.7 }, rz - radius, radius * 2, P, 4, 0.3);
}
staticBack.push(solidSvg(railSlab(RAIL_Y_BACK, RAIL_Z, 2.2), { tone: "hi" }));
staticBack.push(solidSvg(railSlab(RAIL_Y_FRONT, RAIL_Z, 2.2), { tone: "hi" }));

// Signal wire connecting the back right post down to the VAULT capsule
staticBack.push(
  wireSvg(
    iso([120, -38, TOP_Z + 20], P),
    iso([106, 7, TOP_Z + 12], P),
    {
      via: [
        iso([128, -24, TOP_Z + 14], P),
        iso([126, 7, TOP_Z + 10], P),
      ],
      tone: "mid",
      size: 1.2,
    }
  )
);

// 4. Four physical sector trays (seated on deck)
const bayGroups = [];

// Bay 0: SCAN — 4 stacked sector platters
{
  const cx = BAY_X[0];
  const g = [];
  g.push(solidSvg(slabOf({ x: cx - BAY_W / 2, y: BAY_Y, w: BAY_W, d: BAY_D, r: 4 }, TOP_Z, 4, P, 5, 0.5), { tone: "lo" }));
  for (let i = 0; i < 4; i++) {
    const z = TOP_Z + 4 + i * 5.2;
    g.push(
      solidSvg(cylinder(cx, BAY_Y + BAY_D / 2, 16 - i * 1.1, z, 3.8, P, 28, 0.4), {
        tone: i === 3 ? "hi" : "mid",
      })
    );
  }
  g.push(solidSvg(cylinder(cx, BAY_Y + BAY_D / 2, 4.2, TOP_Z + 24.8, 3.2, P, 20, 0.3), { tone: "hi" }));
  g.push(dotsSvg([iso([cx, BAY_Y + BAY_D / 2, TOP_Z + 28], P)], { size: 1.0, tone: "lit" }));
  bayGroups.push(groupSvg(g, { class: "rig-bay", "data-bay": 0 }));
}

// Bay 1: JUNK — 3 cache cartridges seated in a slotted bin
{
  const cx = BAY_X[1];
  const g = [];
  g.push(solidSvg(slabOf({ x: cx - BAY_W / 2, y: BAY_Y, w: BAY_W, d: BAY_D, r: 4 }, TOP_Z, 4, P, 5, 0.5), { tone: "lo" }));
  const heights = [24, 16, 20];
  heights.forEach((h, i) => {
    const bx = cx - 18 + i * 13;
    g.push(
      solidSvg(slabOf({ x: bx, y: BAY_Y + 8, w: 10, d: 38, r: 1.8 }, TOP_Z + 4, h, P, 4, 0.4), {
        tone: i === 0 ? "hi" : "mid",
      })
    );
    // Vent slots on top of each cartridge
    for (let s = 0; s < 3; s++) {
      const sy = BAY_Y + 15 + s * 10;
      g.push(lineSvg(onTop([[bx + 2.5, sy], [bx + 7.5, sy]], TOP_Z + 4 + h, P, false), { tone: "faint", free: true }));
    }
  });
  bayGroups.push(groupSvg(g, { class: "rig-bay", "data-bay": 1 }));
}

// Bay 2: DUPE — paired identical BLAKE3 blocks with comparison bridge
{
  const cx = BAY_X[2];
  const g = [];
  g.push(solidSvg(slabOf({ x: cx - BAY_W / 2, y: BAY_Y, w: BAY_W, d: BAY_D, r: 4 }, TOP_Z, 4, P, 5, 0.5), { tone: "lo" }));
  for (const dx of [-11, 11]) {
    g.push(
      solidSvg(slabOf({ x: cx + dx - 8, y: BAY_Y + 11, w: 16, d: 32, r: 2.2 }, TOP_Z + 4, 21, P, 4, 0.5), {
        tone: "hi",
      })
    );
    g.push(dotsSvg([iso([cx + dx, BAY_Y + 27, TOP_Z + 25], P)], { size: 1.0, tone: "mid" }));
  }
  // Comparison bridge bar across the pair
  g.push(
    solidSvg(slabOf({ x: cx - 12, y: BAY_Y + 24, w: 24, d: 6, r: 1.5 }, TOP_Z + 25, 3, P, 4, 0.3), {
      tone: "mid",
    })
  );
  bayGroups.push(groupSvg(g, { class: "rig-bay", "data-bay": 2 }));
}

// Bay 3: VAULT — sealed cloud offload canister with knurled cap
{
  const cx = BAY_X[3];
  const g = [];
  g.push(solidSvg(slabOf({ x: cx - BAY_W / 2, y: BAY_Y, w: BAY_W, d: BAY_D, r: 4 }, TOP_Z, 4, P, 5, 0.5), { tone: "lo" }));
  g.push(solidSvg(cylinder(cx, BAY_Y + BAY_D / 2, 16, TOP_Z + 4, 22, P, 28, 0.8), { tone: "mid" }));
  // Locking ring band
  g.push(solidSvg(cylinder(cx, BAY_Y + BAY_D / 2, 17.2, TOP_Z + 20, 4.2, P, 28, 0.4), { tone: "hi" }));
  // Knurled cap
  g.push(solidSvg(cylinder(cx, BAY_Y + BAY_D / 2, 12.5, TOP_Z + 26, 7.5, P, 24, 0.6), { tone: "hi" }));
  for (const seg of knurl(cx, BAY_Y + BAY_D / 2, 12.5, TOP_Z + 26, TOP_Z + 33.5, 16, P)) {
    g.push(lineSvg(seg, { tone: "lo" }));
  }
  bayGroups.push(groupSvg(g, { class: "rig-bay", "data-bay": 3 }));
}

// 5. Moving Gantry Carriage (built at x = 0, translated along X in the browser)
const carriage = [];
// Dual bushing blocks clamping the rails
carriage.push(
  solidSvg(slabOf({ x: -16, y: -49, w: 32, d: 22, r: 3 }, RAIL_Z - 7, 14, P, 5, 0.7), {
    tone: "hi",
  })
);
// Cantilever arm reaching forward over the active bay
carriage.push(
  solidSvg(slabOf({ x: -8, y: -32, w: 16, d: 44, r: 2.5 }, RAIL_Z - 2, 7, P, 4, 0.5), {
    tone: "hi",
  })
);
// Knurled manual adjustment knob on top of carriage
carriage.push(solidSvg(cylinder(0, -38, 6.2, RAIL_Z + 7, 9, P, 24, 0.5), { tone: "mid" }));
for (const seg of knurl(0, -38, 6.2, RAIL_Z + 7, RAIL_Z + 16, 12, P)) {
  carriage.push(lineSvg(seg, { tone: "lo" }));
}
// Lit read/sweep probe head hanging over the active bay center (THE one lit accent part)
carriage.push(
  solidSvg(cylinder(0, 7, 6.8, RAIL_Z - 14, 14, P, 24, 0.5), {
    tone: "hi",
    lit: true,
    halo: true,
  })
);
// Probe tip
carriage.push(
  solidSvg(cylinder(0, 7, 2.2, RAIL_Z - 22, 8.5, P, 16, 0.2), {
    tone: "hi",
    lit: true,
  })
);
// Indicator ring dot on top of probe
carriage.push(dotsSvg([iso([0, 7, RAIL_Z + 5.2], P)], { size: 1.5, tone: "hi" }));

const carriageNode = groupSvg(carriage, { id: "rig-carriage", class: "rig-carriage" });

// Compute exact screen-space translation vectors for each bay (offset from x=0)
const dxUnit = translateAlong(P, [1, 0, 0]);
const bayOffsets = BAY_X.map((x) => {
  const m = dxUnit.match(/translate\(([-0-9.]+)\s+([-0-9.]+)\)/);
  if (!m) return [0, 0];
  return [Number((parseFloat(m[1]) * x).toFixed(2)), Number((parseFloat(m[2]) * x).toFixed(2))];
});

// Sort bays back to front (all share y/z so sort by X depth)
const orderedBays = bayGroups
  .map((svg, i) => ({ svg, d: depthOf([BAY_X[i], BAY_Y, TOP_Z], P) }))
  .sort((a, b) => a.d - b.d)
  .map((b) => b.svg);

const body = [
  ...staticBack,
  ...orderedBays,
  carriageNode,
  ...staticFront,
].join("\n");

const svg = `<svg id="sweep-rig-svg" class="iso-svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" role="img" aria-label="Interactive isometric storage sweep rig with four sector trays: Scan, Junk, Duplicates, and Vault">${body}</svg>`;

writeFileSync(join(__dirname, "rig.svg"), svg);
writeFileSync(
  join(__dirname, "rig-meta.json"),
  JSON.stringify({ offsets: bayOffsets }, null, 2)
);
console.log("Generated site/rig.svg", svg.length, "bytes | offsets:", JSON.stringify(bayOffsets));
