'use strict';

function seededRandom(seed) {
  return () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
}

function rect(ctx, color, x, y, width, height) {
  ctx.fillStyle = color;
  ctx.fillRect(Math.round(x), Math.round(y), Math.round(width), Math.round(height));
}

function polygon(ctx, color, points) {
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.moveTo(Math.round(points[0][0]), Math.round(points[0][1]));
  for (const [x, y] of points.slice(1)) ctx.lineTo(Math.round(x), Math.round(y));
  ctx.closePath();
  ctx.fill();
}

function oval(ctx, color, x, y, rx, ry) {
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.ellipse(Math.round(x), Math.round(y), rx, ry, 0, 0, Math.PI * 2);
  ctx.fill();
}

function plantClump(ctx, x, y, colors, tall) {
  const [shadow, leaf, tip] = colors;
  const height = tall ? 13 : 7;
  rect(ctx, shadow, x - 5, y - 2, 12, 4);
  rect(ctx, leaf, x, y - height, 2, height + 1);
  rect(ctx, tip, x, y - height - 1, 1, 3);
  rect(ctx, leaf, x - 4, y - height + 4, 2, height - 3);
  rect(ctx, leaf, x + 4, y - height + 2, 2, height - 1);
  rect(ctx, tip, x + 4, y - height + 2, 1, 2);
  rect(ctx, leaf, x - 6, y - 4, 2, 4);
}

function terrainPlant(ctx, x, y, region, random) {
  const [water, shadow, floor, middle, rock, leaf, tip] = region.colors;
  const tall = random() < .48;
  if (region.biome === 'Arctic' || region.biome === 'Desert') {
    const height = tall ? 13 : 7;
    polygon(ctx, shadow, [[x - 7, y], [x - 5, y - height / 2], [x + 1, y - height], [x + 6, y - height / 2], [x + 7, y + 1]]);
    polygon(ctx, rock, [[x - 4, y - 1], [x + 1, y - height], [x + 4, y - height / 2], [x + 5, y]]);
    rect(ctx, tip, x + 1, y - height, 1, 3);
    return;
  }
  if (region.biome === 'Deep ocean') {
    plantClump(ctx, x, y, [water, leaf, tip], tall);
    oval(ctx, middle, x + 2, y - 6, 4, 2);
    rect(ctx, tip, x - 4, y - 7, 2, 1);
    return;
  }
  if (tall && region.biome !== 'Tundra') {
    const size = 6 + Math.floor(random() * 8);
    oval(ctx, water, x + 3, y + 1, size + 3, size / 2);
    rect(ctx, shadow, x - 2, y - 12, 5, 16);
    polygon(ctx, shadow, [[x - size - 1, y - 8], [x - size, y - 16], [x - 3, y - 24], [x + 5, y - 23], [x + size, y - 14], [x + size, y - 7], [x + 1, y - 4]]);
    polygon(ctx, middle, [[x - size + 1, y - 13], [x - 5, y - 21], [x + 4, y - 22], [x + size - 2, y - 16], [x + size - 4, y - 10], [x - 2, y - 9]]);
    rect(ctx, rock, x - 5, y - 19, 5, 2);
    rect(ctx, rock, x + 2, y - 14, 3, 2);
    rect(ctx, leaf, x - 7, y - 17, 2, 1);
    return;
  }
  plantClump(ctx, x, y, [floor, rock, tip], tall);
}

function makeTerrain(region, seed) {
  const layer = document.createElement('canvas');
  layer.width = 480;
  layer.height = 260;
  const ctx = layer.getContext('2d');
  const random = seededRandom(seed);
  const [water, shadow, floor, middle, light, leaf, tip] = region.colors;
  rect(ctx, shadow, 0, 0, 480, 260);

  // The open fight lanes and darker perimeter are drawn once per region.
  for (let y = 0; y < 260; y += 4) {
    for (let x = 0; x < 480; x += 4) {
      const edge = ((x - 240) / 242) ** 2 + ((y - 136) / 122) ** 2;
      const ridge = Math.sin(x * .036 + y * .025) + Math.cos(y * .062 - x * .018);
      const roll = random();
      let tile = floor;
      if (edge > .83 + ridge * .1) tile = roll > .84 ? floor : edge > 1.28 ? water : shadow;
      else if (roll > .87) tile = middle;
      else if (roll > .82) tile = shadow;
      if (edge < .69 && ridge > 1.35 && roll > .35) tile = middle;
      rect(ctx, tile, x, y, 4, 4);
      if (roll > .946) rect(ctx, edge > .9 ? middle : light, x + 1, y + 2, 2, 1);
    }
  }

  const pools = [[62, 64, 38, 15], [419, 64, 32, 15], [95, 201, 34, 14], [373, 208, 30, 13], [244, 53, 28, 10]];
  for (const [x, y, width, height] of pools) {
    const shift = Math.round((random() - .5) * 20);
    if (region.biome === 'Desert') {
      for (let line = 0; line < 5; line++) rect(ctx, light, x - width + line * 4, y + line * 2, width * 2 - line * 7, 1);
      continue;
    }
    const points = [[x - width, y + shift], [x - width * .59, y - height + shift], [x + width * .56, y - height + shift], [x + width, y - height * .3 + shift], [x + width * .86, y + height * .75 + shift], [x + width * .2, y + height + shift], [x - width * .74, y + height * .66 + shift]];
    polygon(ctx, light, points.map(([px, py]) => [x + (px - x) * 1.07, y + (py - y) * 1.12]));
    polygon(ctx, shadow, points);
    polygon(ctx, water, points.map(([px, py]) => [x + (px - x) * .92, y + (py - y) * .83]));
    for (let i = 0; i < 13; i++) {
      const px = x + (random() - .5) * width * 1.4;
      const py = y + shift + (random() - .5) * height;
      rect(ctx, random() < .15 ? leaf : middle, px, py, 2 + random() * 5, 1);
    }
  }

  for (let i = 0; i < 440; i++) {
    const x = random() * 480;
    const y = random() * 260;
    const edge = ((x - 240) / 242) ** 2 + ((y - 133) / 121) ** 2;
    if (edge > .69 || random() < .026) terrainPlant(ctx, x, y, region, random);
  }

  for (const [x, y] of [[149, 45], [331, 45], [151, 226], [328, 226]]) {
    rect(ctx, water, x - 7, y - 2, 17, 5);
    rect(ctx, shadow, x - 3, y - 14, 7, 17);
    rect(ctx, light, x - 3, y - 14, 7, 2);
    rect(ctx, leaf, x + 1, y - 12, 2, 9);
    rect(ctx, tip, x - 2, y - 11, 1, 2);
  }

  if (region.biome === 'Ginkgo sanctuary') {
    for (let i = 0; i < 60; i++) {
      const angle = i * Math.PI * 2 / 60;
      rect(ctx, light, 240 + Math.cos(angle) * 54, 133 + Math.sin(angle) * 29, 2, 1);
    }
    drawGinkgo(ctx, 240, 83);
  }
  return layer;
}

function drawGinkgo(ctx, x, y) {
  oval(ctx, '#2a3327', x + 7, y + 1, 33, 8);
  polygon(ctx, '#76513d', [[x - 11, y + 5], [x - 4, y - 6], [x - 5, y - 24], [x + 1, y - 31], [x + 6, y - 11], [x + 11, y + 2], [x + 2, y]]);
  polygon(ctx, '#a28550', [[x - 2, y - 22], [x + 2, y - 23], [x + 2, y - 4], [x - 1, y + 3]]);
  polygon(ctx, '#917442', [[x - 33, y - 25], [x - 27, y - 41], [x - 14, y - 47], [x, y - 40], [x + 12, y - 47], [x + 28, y - 40], [x + 34, y - 28], [x + 27, y - 17], [x + 13, y - 13], [x, y - 18], [x - 14, y - 14], [x - 28, y - 17]]);
  polygon(ctx, '#d6ab55', [[x - 31, y - 31], [x - 25, y - 42], [x - 13, y - 46], [x, y - 39], [x + 13, y - 46], [x + 27, y - 40], [x + 32, y - 30], [x + 22, y - 23], [x + 8, y - 25], [x, y - 22], [x - 10, y - 25], [x - 24, y - 22]]);
  for (const [dx, dy] of [[-25, -34], [-17, -40], [-10, -33], [-3, -29], [6, -34], [14, -39], [20, -33], [26, -29]]) {
    rect(ctx, '#ffdc78', x + dx, y + dy, 5, 3);
    rect(ctx, '#fff1aa', x + dx, y + dy, 2, 1);
  }
}

const plantArt = {
  tank: { body: '#775743', edge: '#392e2b', leaf: '#75904d', bright: '#b6ba68' },
  swarm: { body: '#69985b', edge: '#254c3f', leaf: '#a1c16b', bright: '#e7db94' },
  spawner: { body: '#bd735b', edge: '#5b413b', leaf: '#888955', bright: '#f6b477' },
  healer: { body: '#a484bd', edge: '#52425c', leaf: '#749a69', bright: '#e9aae0' },
  stalk: { body: '#64877c', edge: '#33554e', leaf: '#87bcad', bright: '#bde6ca' },
  guardian: { body: '#956b56', edge: '#483036', leaf: '#ab8e54', bright: '#ffca74' },
};

const regionPlantTints = {
  Desert: { tank: '#ab7a50', swarm: '#c5a066', stalk: '#8aa166' },
  Tundra: { tank: '#737989', swarm: '#92aeb0', stalk: '#9bc2bb' },
  Arctic: { tank: '#6a8a98', swarm: '#a3cdd2', spawner: '#b687a6', stalk: '#9ecdd4' },
  Jungle: { tank: '#86684c', swarm: '#8caa52', stalk: '#75a76f' },
  'Deep ocean': { tank: '#63878e', swarm: '#75b9ab', spawner: '#ad7aaf', healer: '#9d96cf', stalk: '#71b9b9' },
};

function drawSwarm(ctx, x, y, biome, color, edge, leaf, bright) {
  if (biome === 'Desert') {
    rect(ctx, edge, x - 4, y - 12, 8, 13);
    rect(ctx, color, x - 3, y - 11, 6, 10);
    rect(ctx, color, x - 7, y - 9, 4, 5);
    rect(ctx, color, x + 3, y - 7, 4, 5);
    rect(ctx, bright, x - 6, y - 9, 1, 1);
    rect(ctx, bright, x + 5, y - 7, 1, 1);
    rect(ctx, bright, x - 2, y - 7, 1, 2);
    rect(ctx, bright, x + 1, y - 7, 1, 2);
    return;
  }
  if (biome === 'Arctic' || biome === 'Tundra') {
    polygon(ctx, edge, [[x - 8, y], [x - 7, y - 7], [x - 4, y - 9], [x + 3, y - 9], [x + 8, y - 5], [x + 6, y]]);
    rect(ctx, color, x - 5, y - 7, 10, 6);
    rect(ctx, '#e2dde3', x - 4, y - 8, 3, 2);
    rect(ctx, '#e2dde3', x + 1, y - 10, 3, 3);
    rect(ctx, '#ebc990', x - 1, y - 5, 3, 1);
    return;
  }
  if (biome === 'Jungle' || biome === 'Deep ocean') {
    const frond = biome === 'Deep ocean' ? '#a1e2ca' : leaf;
    polygon(ctx, edge, [[x - 6, y + 1], [x - 8, y - 8], [x - 3, y - 5], [x, y - 15], [x + 4, y - 5], [x + 8, y - 9], [x + 5, y]]);
    polygon(ctx, color, [[x - 4, y], [x - 5, y - 5], [x - 1, y - 3], [x + 1, y - 10], [x + 4, y - 3], [x + 5, y - 6], [x + 3, y]]);
    rect(ctx, frond, x, y - 13, 2, 5);
    rect(ctx, bright, x - 2, y - 4, 2, 1);
    rect(ctx, bright, x + 2, y - 4, 2, 1);
    return;
  }
  polygon(ctx, edge, [[x - 7, y - 2], [x - 8, y - 7], [x - 4, y - 11], [x + 3, y - 10], [x + 8, y - 6], [x + 5, y], [x - 3, y + 1]]);
  polygon(ctx, color, [[x - 6, y - 4], [x - 4, y - 9], [x + 3, y - 8], [x + 6, y - 5], [x + 3, y - 1], [x - 2, y - 1]]);
  rect(ctx, leaf, x - 3, y - 8, 5, 2);
  rect(ctx, bright, x - 4, y - 4, 2, 1);
  rect(ctx, bright, x + 1, y - 4, 2, 1);
  rect(ctx, edge, x + 4, y - 7, 3, 1);
}

function drawEnemy(ctx, enemy, region, now, showHealth = true) {
  const x = Math.round(enemy.x);
  const ground = Math.round(enemy.y);
  const y = ground + Math.round(Math.sin(now * 7 + enemy.id) * (enemy.kind === 'swarm' ? 1.4 : .6));
  const { body, edge, leaf, bright } = plantArt[enemy.kind];
  const color = enemy.flash > 0 ? '#fff1c0' : regionPlantTints[region.biome]?.[enemy.kind] || body;
  const r = enemy.radius;
  oval(ctx, '#0e1a1ab5', x, ground + 2, r, Math.max(2, r * .32));
  if (enemy.kind === 'tank' || enemy.kind === 'guardian') {
    const scale = enemy.kind === 'guardian' ? 1.32 : 1;
    ctx.save();
    ctx.translate(x, y);
    ctx.scale(scale, scale);
    polygon(ctx, edge, [[-13, -1], [-10, -8], [-13, -13], [-11, -19], [-7, -15], [-6, -22], [1, -25], [8, -21], [10, -15], [14, -14], [15, -9], [10, -7], [13, 0], [4, 1], [1, -2], [-4, 1]]);
    polygon(ctx, color, [[-9, -2], [-6, -9], [-8, -15], [-5, -21], [2, -22], [8, -18], [7, -11], [10, -3], [5, -2], [2, -6], [-2, -3]]);
    rect(ctx, leaf, -8, -22, 15, 4);
    rect(ctx, leaf, -11, -19, 6, 3);
    rect(ctx, leaf, 5, -21, 5, 4);
    rect(ctx, bright, -5, -23, 4, 2);
    rect(ctx, '#f4b47e', -5, -15, 3, 2);
    rect(ctx, '#f4b47e', 2, -15, 3, 2);
    rect(ctx, edge, -1, -11, 3, 4);
    ctx.restore();
  } else if (enemy.kind === 'swarm') {
    drawSwarm(ctx, x, y, region.biome, color, edge, leaf, bright);
  } else if (enemy.kind === 'spawner' || enemy.kind === 'healer') {
    const root = enemy.kind === 'healer';
    rect(ctx, leaf, x - 1, y - 19, 3, 7);
    rect(ctx, leaf, x - 5, y - 17, 4, 2);
    rect(ctx, leaf, x + 2, y - 21, 4, 3);
    polygon(ctx, edge, [[x - r, y - 6], [x - r + 2, y - 13], [x - 4, y - 16], [x + 5, y - 16], [x + r, y - 11], [x + r, y - 5], [x + 3, y + 1], [x - 4, y]]);
    polygon(ctx, color, [[x - r + 2, y - 8], [x - 4, y - 14], [x + 5, y - 14], [x + r - 2, y - 10], [x + 4, y - 4], [x - 4, y - 4]]);
    rect(ctx, bright, x - 3, y - 12, 4, 2);
    rect(ctx, bright, x + 3, y - 10, 2, 2);
    if (root) rect(ctx, bright, x - 1, y - 2, 2, 3);
  } else {
    rect(ctx, edge, x - 3, y - 15, 6, 15);
    rect(ctx, color, x - 1, y - 15, 2, 15);
    rect(ctx, leaf, x - 7, y - 8, 6, 3);
    rect(ctx, leaf, x + 2, y - 5, 6, 2);
    polygon(ctx, edge, [[x - 8, y - 17], [x - 5, y - 22], [x + 4, y - 22], [x + 8, y - 17], [x + 4, y - 12], [x - 5, y - 12]]);
    rect(ctx, color, x - 5, y - 20, 10, 5);
    rect(ctx, bright, x - 2, y - 18, 5, 2);
  }
  if (showHealth && (enemy.hp < enemy.maxHp || enemy.kind === 'guardian')) {
    rect(ctx, '#18241d', x - r, y + 5, r * 2, 3);
    rect(ctx, '#e69075', x - r, y + 5, r * 2 * Math.max(0, enemy.hp / enemy.maxHp), 2);
  }
}

function drawHero(ctx, hero, now, moving) {
  const x = Math.round(hero.x);
  const y = Math.round(hero.y - (moving ? Math.abs(Math.sin(now * 19)) * 2 : 0));
  const facing = Math.cos(hero.angle) >= 0 ? 1 : -1;
  const coat = hero.invulnerable > 0 && Math.floor(now * 26) % 2 === 0 ? '#ecdb92' : '#bca95e';
  oval(ctx, '#101d1cbb', x, hero.y + 2, 7, 3);
  rect(ctx, '#27332c', x - 5, y - 10, 10, 9);
  rect(ctx, '#27332c', x - 4, y - 1, 3, 3);
  rect(ctx, '#27332c', x + 2, y - 1, 3, 3);
  rect(ctx, '#584935', x - 5, y - 17, 10, 9);
  rect(ctx, coat, x - 4, y - 11, 8, 8);
  rect(ctx, '#e0c579', x - 4, y - 17, 8, 4);
  rect(ctx, '#758e81', x - 4, y - 13, 8, 4);
  rect(ctx, '#d2ead3', x + (facing > 0 ? 0 : -4), y - 13, 4, 1);
  rect(ctx, '#6f5743', x - 4, y - 6, 8, 2);
  rect(ctx, '#f1af61', x - 1, y - 6, 2, 2);
  ctx.save();
  ctx.translate(x, y - 7);
  ctx.rotate(hero.angle);
  rect(ctx, '#263d38', 3, -2, 11, 4);
  rect(ctx, '#a6bbae', 5, -2, 7, 2);
  rect(ctx, '#e4c172', 12, -1, 2, 2);
  ctx.restore();
}

function drawAmbience(ctx, region, now) {
  const [, , , , light, leaf, tip] = region.colors;
  for (let i = 0; i < 27; i++) {
    const x = (i * 71 + now * (i % 3 + 1) * 2) % 480;
    const y = 17 + (i * 47) % 222 + Math.sin(now * .65 + i * 1.7) * 5;
    const wave = Math.sin(now * 1.2 + i);
    if (wave < -.4) continue;
    ctx.globalAlpha = .22 + wave * .29;
    rect(ctx, i % 5 === 0 ? tip : i % 2 ? light : leaf, x, y, i % 5 === 0 ? 2 : 1, 1);
  }
  ctx.globalAlpha = 1;
}
