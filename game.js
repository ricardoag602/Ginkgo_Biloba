'use strict';

const element = id => document.getElementById(id);
const canvas = element('field');
const ctx = canvas.getContext('2d', { alpha: false });
const ui = {
  sector: element('sector-name'), count: element('sector-count'), route: element('route'),
  track: element('track-name'), style: element('track-meta'), loadout: element('loadout'),
  fill: element('beat-fill'), beats: [...element('beat-row').children], streak: element('streak'),
  rhythm: element('rhythm-message'), toast: element('combat-toast'), hostiles: element('hostiles'),
  hud: element('arena-hud'), health: element('health-pips'), hp: element('health-label'),
  overlay: element('overlay'), panel: element('panel'), pause: element('pause-button'),
  audio: element('audio-button'), guide: element('guide'), guideButton: element('guide-button'),
};
const music = new ExpeditionMusic();
const maxHealth = 8;
const movementKeys = {
  KeyW: 'up', ArrowUp: 'up', KeyS: 'down', ArrowDown: 'down',
  KeyA: 'left', ArrowLeft: 'left', KeyD: 'right', ArrowRight: 'right',
};
const keyState = new Set();
const touchState = new Map();
const aim = { x: 240, y: 100, active: false };
const current = {
  state: 'title', region: 0, time: 0, lastFrame: 0, seed: 120505,
  hero: null, enemies: [], shots: [], spores: [], particles: [], effects: [],
};

function addEnemy(kind, x, y) {
  const stats = enemyKinds[kind];
  current.enemies.push({
    kind, x, y, id: ++current.enemyId, radius: stats.radius, hp: stats.hp, maxHp: stats.hp,
    cooldown: randomBetween(.2, 1.1), ability: stats.ability || 0, spawnCount: 0,
    windup: 0, flash: 0, burn: 0, slow: 0,
  });
}

function setRegion(index, preview = false) {
  current.region = index;
  current.time = 0;
  current.enemyId = 0;
  current.enemies.length = 0;
  current.shots.length = 0;
  current.spores.length = 0;
  current.particles.length = 0;
  current.effects.length = 0;
  current.toast = '';
  current.toastTime = 0;
  const region = regions[index];
  current.terrain = makeTerrain(region, current.seed + index * 3451);
  current.hero = {
    x: 240, y: 211, angle: -Math.PI / 2, hp: preview || index === 0 ? maxHealth : Math.min(maxHealth, current.hero.hp + 2),
    speed: 92, cooldown: 0, dash: 0, dashCooldown: 0, invulnerable: 0, moving: false,
  };
  const rotation = preview ? 0 : randomBetween(-.32, .32);
  region.plants.forEach((kind, position) => {
    const angle = -Math.PI / 2 + rotation + position * Math.PI * 2 / region.plants.length;
    const x = 240 + Math.cos(angle) * (preview ? 168 : randomBetween(130, 174));
    const y = 119 + Math.sin(angle) * (preview ? 65 : randomBetween(57, 75));
    addEnemy(kind, x, y);
  });
  current.streak = 0;
  current.lastJudged = -1;
  aim.active = false;
  updateRegionUI();
  updateVitals();
  resetBeatUI();
  if (!preview) {
    music.begin(region);
    setState('running');
  }
}

function updateRegionUI() {
  const region = regions[current.region];
  ui.sector.textContent = region.name.toUpperCase();
  ui.count.textContent = 'REGION ' + String(current.region + 1).padStart(2, '0') + ' / ' + String(regions.length).padStart(2, '0');
  ui.track.textContent = region.track.toUpperCase();
  ui.style.textContent = region.bpm + ' BPM · ' + region.style.toUpperCase();
  ui.route.replaceChildren(...regions.map((entry, index) => {
    const mark = document.createElement('i');
    mark.title = entry.name + ' · ' + entry.biome;
    mark.className = index === current.region ? 'current' : index < current.region ? 'cleared' : '';
    return mark;
  }));
  ui.route.setAttribute('aria-label', 'Region ' + (current.region + 1) + ' of ' + regions.length + ': ' + region.name);
  const loadout = current.loadout || {};
  const names = [loadout.barrel?.name || 'Field Driver', loadout.core?.name, loadout.grip?.name || 'Stock grip'].filter(Boolean);
  ui.loadout.replaceChildren();
  names.forEach((name, index) => {
    if (index) {
      const divider = document.createElement('span');
      divider.className = 'loadout-divider';
      divider.textContent = ' / ';
      ui.loadout.append(divider);
    }
    ui.loadout.append(name);
  });
}

function updateVitals() {
  const hp = current.hero.hp;
  ui.health.replaceChildren(...Array.from({ length: maxHealth }, (_, i) => {
    const pip = document.createElement('i');
    pip.className = i < hp ? '' : 'empty';
    return pip;
  }));
  ui.hp.textContent = hp + ' / ' + maxHealth;
  ui.hostiles.textContent = current.enemies.length;
}

function updateStreak() {
  ui.streak.firstChild.textContent = current.streak;
}

function resetBeatUI() {
  updateStreak();
  ui.rhythm.textContent = 'STRIKE ON THE PULSE';
  ui.toast.textContent = '';
  ui.fill.style.transform = 'scaleX(0)';
  ui.beats.forEach(beat => beat.classList.remove('lit'));
  current.activeBeat = -1;
}

function setState(state) {
  current.state = state;
  ui.overlay.hidden = state === 'running';
  ui.hud.hidden = state === 'title';
  ui.pause.disabled = state !== 'running' && state !== 'paused';
  ui.pause.textContent = state === 'paused' ? 'Resume' : 'Pause';
  if (state === 'running') {
    current.lastFrame = performance.now() / 1000;
    canvas.focus({ preventScroll: true });
  } else {
    music.stop();
    keyState.clear();
    touchState.clear();
    ui.toast.textContent = '';
  }
}

function panel(kicker, title, accent, copy, wide = false) {
  ui.panel.classList.toggle('wide', wide);
  const label = document.createElement('p');
  label.className = 'eyebrow panel-kicker';
  label.textContent = kicker;
  const heading = document.createElement('h2');
  heading.append(title);
  if (accent) {
    const emphasis = document.createElement('em');
    emphasis.textContent = accent;
    heading.append(emphasis);
  }
  const description = document.createElement('p');
  description.className = 'panel-copy';
  description.textContent = copy;
  ui.panel.replaceChildren(label, heading, description);
}

function primaryButton(label, action) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'primary';
  button.textContent = label;
  button.addEventListener('click', action);
  ui.panel.append(button);
  button.focus({ preventScroll: true });
}

function startExpedition() {
  music.unlock();
  current.seed = Math.floor(Math.random() * 2147483647);
  current.loadout = {};
  current.best = 0;
  setRegion(0);
}

function finishRegion() {
  const region = regions[current.region];
  if (current.region === regions.length - 1) {
    setState('won');
    ui.route.lastChild.className = 'cleared';
    panel('EXPEDITION COMPLETE', 'The pulse ', 'returns.', 'The ginkgo is alive. You bring a sample of its sap back to the vault. Hours later, the first infected seedling there grows a healthy leaf.');
    primaryButton('Begin a new expedition', startExpedition);
    return;
  }
  setState('upgrade');
  panel(region.name.toUpperCase() + ' CLEARED', 'Fit a ', 'new part.', region.discovery, true);
  const choices = document.createElement('div');
  choices.className = 'choices';
  for (const [slot, options] of Object.entries(parts)) {
    const eligible = options.filter(option => option !== current.loadout[slot]);
    const part = eligible[Math.floor(Math.random() * eligible.length)];
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'choice';
    const type = document.createElement('span');
    type.className = 'eyebrow';
    type.textContent = slot.toUpperCase();
    const name = document.createElement('strong');
    name.textContent = part.name;
    const description = document.createElement('small');
    description.textContent = part.description;
    button.append(type, name, description);
    button.addEventListener('click', () => {
      current.loadout[slot] = part;
      music.unlock();
      setRegion(current.region + 1);
    });
    choices.append(button);
  }
  ui.panel.append(choices);
  choices.firstChild.focus({ preventScroll: true });
  const next = document.createElement('p');
  next.className = 'panel-foot';
  next.textContent = 'Next · ' + regions[current.region + 1].name + ' · +2 vitals';
  ui.panel.append(next);
}

function pause() {
  if (current.state !== 'running') return;
  current.pauseOffset = Math.max(0, music.elapsed(performance.now() / 1000));
  setState('paused');
  panel('EXPEDITION PAUSED', 'Take a ', 'breath.', 'Your place in the expedition and the beat are saved.');
  primaryButton('Resume expedition', resume);
}

function resume() {
  if (current.state !== 'paused' || ui.guide.open) return;
  music.unlock();
  music.begin(regions[current.region], current.pauseOffset);
  setState('running');
}

function directions() {
  const active = new Set([...keyState, ...touchState.values()]);
  const x = +active.has('right') - +active.has('left');
  const y = +active.has('down') - +active.has('up');
  const length = Math.hypot(x, y) || 1;
  return { x: x / length, y: y / length };
}

function dash() {
  const hero = current.hero;
  if (current.state !== 'running' || hero.dashCooldown > 0) return;
  const move = directions();
  hero.dashX = move.x || move.y ? move.x : Math.cos(hero.angle);
  hero.dashY = move.x || move.y ? move.y : Math.sin(hero.angle);
  hero.dash = .18;
  hero.dashCooldown = .72;
  hero.invulnerable = Math.max(hero.invulnerable, .22);
  burst(hero.x, hero.y - 3, '#b6c9ac', 10, 48);
}

function fire(usePointer) {
  const hero = current.hero;
  if (current.state !== 'running' || hero.cooldown > 0) return;
  const timing = music.timing(performance.now() / 1000);
  const { barrel, core, grip } = current.loadout;
  const windowSize = grip?.mode === 'wide' ? .166 : .117;
  const onBeat = timing.error <= windowSize && current.lastJudged !== timing.beat;
  const perfect = onBeat && timing.error <= .058;
  if (onBeat) {
    current.lastJudged = timing.beat;
    current.streak++;
    current.best = Math.max(current.streak, current.best);
    if (grip?.mode === 'cadence' && current.streak % 4 === 0 && hero.hp < maxHealth) {
      hero.hp++;
      updateVitals();
    }
  } else {
    current.streak = 0;
  }
  current.toast = perfect ? 'PERFECT' : onBeat ? 'ON BEAT' : 'OFF BEAT';
  current.toastTime = .40;
  updateStreak();
  music.strike(onBeat);
  hero.cooldown = .22;
  const nearest = usePointer ? aim : current.enemies.reduce(
    (best, enemy) => !best || distance(hero, enemy) < distance(hero, best) ? enemy : best, null,
  );
  if (nearest) hero.angle = angleTo(hero, nearest);
  const damage = onBeat ? 27 + (perfect ? 6 : 0) + Math.min(12, (current.streak - 1) * 1.5) : 13;
  const bonus = grip?.mode === 'downbeat' && onBeat && timing.beat % 4 === 0 ? 12 : 0;
  const mode = barrel?.mode;
  const color = core?.mode === 'burn' ? '#ff9f65' : core?.mode === 'slow' ? '#a3e3ec' : core?.mode === 'arc' ? '#cbabff' : onBeat ? '#ffe086' : '#cae3c1';
  const pattern = mode === 'spread' ? [[-.22, .57], [0, .57], [.22, .57]]
    : mode === 'whorl' ? [[0, 1.12], [2.85, .63], [-2.85, .63]] : [[0, 1]];
  for (const [offset, multiplier] of pattern) {
    const direction = hero.angle + offset;
    const dx = Math.cos(direction);
    const dy = Math.sin(direction);
    current.shots.push({
      x: hero.x + dx * 9, y: hero.y + dy * 9, vx: dx * 291, vy: dy * 291,
      hp: (damage + bonus) * multiplier, duration: mode === 'pierce' ? 1.15 : mode === 'spread' ? .58 : .83,
      pierce: mode === 'pierce' ? 3 : 1, hits: new Set(), onBeat, color, core: core?.mode,
    });
  }
  burst(hero.x + Math.cos(hero.angle) * 10, hero.y + Math.sin(hero.angle) * 10 - 4, color, onBeat ? 9 : 4, 37);
}

function burst(x, y, color, count, speed) {
  for (let i = 0; i < count; i++) {
    const angle = randomBetween(0, Math.PI * 2);
    const velocity = randomBetween(speed / 4, speed);
    current.particles.push({
      x, y, color, dx: Math.cos(angle) * velocity, dy: Math.sin(angle) * velocity,
      time: randomBetween(.17, .55), size: Math.random() < .68 ? 1 : 2,
    });
  }
}

function hurtHero(amount) {
  const hero = current.hero;
  if (hero.invulnerable > 0) return;
  hero.hp = Math.max(0, hero.hp - amount);
  hero.invulnerable = .75;
  burst(hero.x, hero.y - 4, '#f29376', 11, 54);
  updateVitals();
  if (hero.hp === 0) {
    setState('lost');
    panel('EXPEDITION LOST', 'The roots ', 'closed in.', 'You reached ' + regions[current.region].name + ' and landed ' + current.best + ' consecutive on-beat strikes.');
    primaryButton('Try again', startExpedition);
  }
}

function keepInBounds(entity) {
  entity.x = clamp(entity.x, bounds.left, bounds.right);
  entity.y = clamp(entity.y, bounds.top, bounds.bottom);
}

function moveHero(dt) {
  const hero = current.hero;
  const move = directions();
  const speed = hero.dash > 0 ? 240 : hero.speed;
  const dx = hero.dash > 0 ? hero.dashX : move.x;
  const dy = hero.dash > 0 ? hero.dashY : move.y;
  hero.x += dx * dt * speed;
  hero.y += dy * dt * speed;
  hero.moving = Boolean(dx || dy);
  if (aim.active) hero.angle = angleTo(hero, aim);
  else if (hero.moving) hero.angle = Math.atan2(dy, dx);
  for (const timer of ['cooldown', 'dash', 'dashCooldown', 'invulnerable']) hero[timer] -= dt;
  keepInBounds(hero);
}

function enemyAbility(enemy) {
  if (enemy.kind === 'healer') {
    for (const ally of current.enemies) {
      if (ally.hp <= 0 || ally.hp >= ally.maxHp || distance(ally, enemy) > 65) continue;
      ally.hp = Math.min(ally.maxHp, ally.hp + (ally === enemy ? 8 : 14));
      burst(ally.x, ally.y - 6, '#e0c2e9', 5, 24);
    }
    current.effects.push({ kind: 'ring', x: enemy.x, y: enemy.y, radius: 65, color: '#d5acd9', time: .36 });
  } else if (enemy.spawnCount < 4 && current.enemies.length < 13) {
    enemy.spawnCount++;
    const angle = randomBetween(0, Math.PI * 2);
    addEnemy('swarm', clamp(enemy.x + Math.cos(angle) * 19, bounds.left, bounds.right),
      clamp(enemy.y + Math.sin(angle) * 19, bounds.top, bounds.bottom));
    burst(enemy.x, enemy.y - 4, '#dbab73', 9, 35);
    ui.hostiles.textContent = current.enemies.length;
  }
}

function emitSpore(enemy, direction) {
  const speed = enemy.kind === 'guardian' ? 95 : 114;
  current.spores.push({
    x: enemy.x, y: enemy.y, vx: Math.cos(direction) * speed, vy: Math.sin(direction) * speed, duration: 3,
  });
}

function attackEnemy(enemy, stats) {
  enemy.cooldown = stats.recovery;
  if (enemy.kind === 'stalk') {
    emitSpore(enemy, enemy.target);
    return;
  }
  if (enemy.kind === 'guardian') {
    for (let offset = -.44; offset <= .44; offset += .22) emitSpore(enemy, enemy.target + offset);
  }
  current.effects.push({ kind: 'ring', x: enemy.x, y: enemy.y, radius: stats.reach + 3, color: '#e99171', time: .27 });
  if (distance(enemy, current.hero) <= stats.reach + 3) hurtHero(enemy.kind === 'guardian' ? 2 : 1);
}

function moveEnemies(dt) {
  const hero = current.hero;
  const count = current.enemies.length;
  for (let index = 0; index < count && current.state === 'running'; index++) {
    const enemy = current.enemies[index];
    const stats = enemyKinds[enemy.kind];
    enemy.cooldown -= dt;
    enemy.flash -= dt;
    enemy.slow -= dt;
    if (enemy.burn > 0) {
      enemy.burn -= dt;
      enemy.hp -= 8 * dt;
    }
    if (enemy.hp <= 0) continue;
    if (stats.ability) {
      enemy.ability -= dt;
      if (enemy.ability <= 0) {
        enemyAbility(enemy);
        enemy.ability = stats.ability;
      }
    }
    if (enemy.windup > 0) {
      enemy.windup -= dt;
      if (enemy.windup <= 0) attackEnemy(enemy, stats);
      continue;
    }
    const gap = distance(enemy, hero);
    const destination = angleTo(enemy, hero);
    if (gap <= stats.reach && enemy.cooldown <= 0) {
      enemy.target = destination;
      enemy.windup = stats.windup;
      continue;
    }
    const ranged = enemy.kind === 'stalk';
    const preferred = ranged ? 96 : stats.reach * .69;
    const motion = gap > preferred ? 1 : ranged && gap < 55 ? -.8 : 0;
    const speed = stats.speed * (enemy.slow > 0 ? .52 : 1);
    enemy.x += Math.cos(destination) * speed * dt * motion;
    enemy.y += Math.sin(destination) * speed * dt * motion;
    for (let previous = 0; previous < index; previous++) {
      const other = current.enemies[previous];
      const overlap = enemy.radius + other.radius - distance(enemy, other);
      if (overlap > 0 && other.hp > 0) {
        const angle = angleTo(other, enemy);
        enemy.x += Math.cos(angle) * overlap * dt * 5;
        enemy.y += Math.sin(angle) * overlap * dt * 5;
      }
    }
    keepInBounds(enemy);
  }
}

function damageEnemy(shot, enemy) {
  enemy.hp -= shot.hp;
  enemy.flash = .096;
  if (shot.core === 'burn') enemy.burn = 2;
  if (shot.core === 'slow') enemy.slow = 2;
  if (shot.core === 'arc' && shot.onBeat) {
    const ally = current.enemies.find(other => other !== enemy && other.hp > 0 && distance(enemy, other) <= 48);
    if (ally) {
      ally.hp -= 13;
      ally.flash = .096;
      current.effects.push({ kind: 'arc', x: enemy.x, y: enemy.y - 6, x2: ally.x, y2: ally.y - 6, time: .19 });
    }
  }
  burst(enemy.x, enemy.y - 5, shot.color, shot.onBeat ? 7 : 4, 46);
}

function moveProjectiles(dt) {
  for (const shot of current.shots) {
    shot.x += shot.vx * dt;
    shot.y += shot.vy * dt;
    shot.duration -= dt;
    if (shot.duration <= 0) continue;
    for (const enemy of current.enemies) {
      if (enemy.hp <= 0 || shot.hits.has(enemy.id) || distance(shot, enemy) > enemy.radius + 3) continue;
      shot.hits.add(enemy.id);
      damageEnemy(shot, enemy);
      if (--shot.pierce === 0) {
        shot.duration = 0;
        break;
      }
    }
  }
  for (const spore of current.spores) {
    if (current.state !== 'running') break;
    spore.x += spore.vx * dt;
    spore.y += spore.vy * dt;
    spore.duration -= dt;
    if (spore.duration > 0 && distance(spore, current.hero) <= 7) {
      hurtHero(1);
      spore.duration = 0;
    }
  }
  const live = projectile => projectile.duration > 0 && projectile.x > 0 && projectile.x < 480 && projectile.y > 0 && projectile.y < 260;
  current.shots = current.shots.filter(live);
  current.spores = current.spores.filter(live);
}

function update(now, dt) {
  current.time += dt;
  music.tick(now);
  moveHero(dt);
  moveEnemies(dt);
  if (current.state !== 'running') return;
  moveProjectiles(dt);
  if (current.state !== 'running') return;
  const startCount = current.enemies.length;
  current.enemies = current.enemies.filter(enemy => {
    if (enemy.hp > 0) return true;
    burst(enemy.x, enemy.y - 5, plantArt[enemy.kind].bright, 14, 67);
    return false;
  });
  if (startCount !== current.enemies.length) ui.hostiles.textContent = current.enemies.length;
  for (const particle of current.particles) {
    particle.x += particle.dx * dt;
    particle.y += particle.dy * dt;
    particle.time -= dt;
  }
  for (const effect of current.effects) effect.time -= dt;
  current.particles = current.particles.filter(particle => particle.time > 0);
  current.effects = current.effects.filter(effect => effect.time > 0);
  if (!current.enemies.length) {
    finishRegion();
    return;
  }
  const timing = music.timing(now);
  const pulse = timing.error < .10 ? timing.beat % 4 : -1;
  if (pulse !== current.activeBeat) {
    ui.beats.forEach((beat, index) => beat.classList.toggle('lit', index === pulse));
    current.activeBeat = pulse;
  }
  ui.fill.style.transform = 'scaleX(' + timing.phase.toFixed(3) + ')';
  current.toastTime -= dt;
  const message = current.toastTime > 0 ? current.toast : '';
  if (ui.toast.textContent !== message) {
    ui.toast.textContent = message;
    ui.rhythm.textContent = message || 'STRIKE ON THE PULSE';
  }
}

function line(color, width, x1, y1, x2, y2) {
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.beginPath();
  ctx.moveTo(Math.round(x1), Math.round(y1));
  ctx.lineTo(Math.round(x2), Math.round(y2));
  ctx.stroke();
}

function ring(color, x, y, radius, alpha) {
  ctx.globalAlpha = alpha;
  ctx.strokeStyle = color;
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.arc(Math.round(x), Math.round(y), radius, 0, Math.PI * 2);
  ctx.stroke();
  ctx.globalAlpha = 1;
}

function draw(now) {
  const region = regions[current.region];
  ctx.drawImage(current.terrain, 0, 0);
  drawAmbience(ctx, region, now);
  for (const effect of current.effects) {
    if (effect.kind === 'arc') line('#d8baff', 1.2, effect.x, effect.y, effect.x2, effect.y2);
    else ring(effect.color, effect.x, effect.y, effect.radius, effect.time * 1.8);
  }
  for (const enemy of current.enemies) {
    if (enemy.windup <= 0) continue;
    const stats = enemyKinds[enemy.kind];
    if (enemy.kind === 'stalk') {
      line('#df947280', 1, enemy.x, enemy.y - 2, enemy.x + Math.cos(enemy.target) * stats.reach, enemy.y - 2 + Math.sin(enemy.target) * stats.reach);
    } else {
      ring('#ffe29a', enemy.x, enemy.y, stats.reach + 3, .46 + .47 * (1 - enemy.windup / stats.windup));
    }
  }
  const actors = [...current.enemies, current.hero].sort((a, b) => a.y - b.y);
  for (const actor of actors) {
    if (actor === current.hero) drawHero(ctx, actor, now, actor.moving && current.state === 'running');
    else drawEnemy(ctx, actor, region, now, current.state !== 'title');
  }
  for (const shot of current.shots) {
    line(shot.color, shot.onBeat ? 2 : 1, shot.x - shot.vx * .023, shot.y - 5 - shot.vy * .023, shot.x, shot.y - 5);
    rect(ctx, '#fff0c2', shot.x - 1, shot.y - 6, 2, 2);
  }
  for (const spore of current.spores) {
    oval(ctx, '#843d55', spore.x, spore.y - 4, 4, 3);
    rect(ctx, '#f2a092', spore.x - 1, spore.y - 5, 3, 2);
  }
  for (const particle of current.particles) rect(ctx, particle.color, particle.x, particle.y, particle.size, particle.size);
  if (current.state === 'running' && aim.active) {
    line('#f3e1a48c', 1, aim.x - 4, aim.y, aim.x + 4, aim.y);
    line('#f3e1a48c', 1, aim.x, aim.y - 4, aim.x, aim.y + 4);
  }
}

function frame(milliseconds) {
  const now = milliseconds / 1000;
  const dt = clamp(now - current.lastFrame, 0, .033);
  current.lastFrame = now;
  if (current.state === 'running') update(now, dt);
  draw(current.state === 'running' || current.state === 'title' ? now : current.pauseVisual);
  if (current.state === 'running' || current.state === 'title') current.pauseVisual = now;
  requestAnimationFrame(frame);
}

function getAim(event) {
  const box = canvas.getBoundingClientRect();
  aim.x = (event.clientX - box.left) * canvas.width / box.width;
  aim.y = (event.clientY - box.top) * canvas.height / box.height;
  aim.active = event.pointerType !== 'touch';
}

canvas.tabIndex = -1;
canvas.addEventListener('pointermove', getAim);
canvas.addEventListener('pointerleave', () => { aim.active = false; });
canvas.addEventListener('pointerdown', event => {
  if (event.button !== 0) return;
  event.preventDefault();
  getAim(event);
  fire(true);
});
document.addEventListener('keydown', event => {
  if (ui.guide.open) return;
  if (event.code === 'Escape') {
    if (!event.repeat && current.state === 'running') pause();
    else if (!event.repeat && current.state === 'paused') resume();
    return;
  }
  if (current.state !== 'running') return;
  if (movementKeys[event.code]) {
    event.preventDefault();
    keyState.add(movementKeys[event.code]);
  } else if (event.code === 'Space' && !(event.target instanceof HTMLButtonElement)) {
    event.preventDefault();
    if (!event.repeat) fire(false);
  } else if (event.code === 'ShiftLeft' || event.code === 'ShiftRight') {
    if (!event.repeat) dash();
  }
});
document.addEventListener('keyup', event => {
  if (movementKeys[event.code]) keyState.delete(movementKeys[event.code]);
});
for (const button of document.querySelectorAll('[data-move]')) {
  button.addEventListener('pointerdown', event => {
    event.preventDefault();
    button.setPointerCapture(event.pointerId);
    if (current.state === 'running') touchState.set(event.pointerId, button.dataset.move);
  });
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    button.addEventListener(type, event => touchState.delete(event.pointerId));
  }
}
element('touch-dash').addEventListener('pointerdown', event => { event.preventDefault(); dash(); });
element('touch-strike').addEventListener('pointerdown', event => { event.preventDefault(); fire(false); });
element('start-button').addEventListener('click', startExpedition);
ui.pause.addEventListener('click', () => current.state === 'paused' ? resume() : pause());
ui.audio.addEventListener('click', () => {
  music.setMuted(!music.muted);
  ui.audio.setAttribute('aria-pressed', String(!music.muted));
  ui.audio.lastChild.textContent = music.muted ? ' Sound off' : ' Sound on';
});
ui.guideButton.addEventListener('click', () => {
  pause();
  ui.guide.showModal();
});
element('close-guide').addEventListener('click', () => ui.guide.close());
element('guide-route').textContent = regions.map(region => region.biome).join(' → ');
window.addEventListener('blur', pause);
document.addEventListener('visibilitychange', () => {
  if (document.hidden) pause();
});

current.pauseVisual = performance.now() / 1000;
setRegion(0, true);
requestAnimationFrame(frame);
