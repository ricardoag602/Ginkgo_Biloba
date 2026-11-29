'use strict';

const regions = [
  {
    name: 'Blackwater Fen', biome: 'Swamp', track: 'Blackwater Signal', bpm: 112,
    style: 'Electro rock', groove: 'rock', root: 43,
    colors: ['#142e2d', '#254238', '#304c40', '#40594a', '#596e54', '#7c9863', '#a8ba7a'],
    plants: ['tank', 'swarm', 'swarm', 'swarm', 'swarm', 'spawner'],
    discovery: 'A living root pulses beneath the water. Every infected plant within reach answers it on the same beat.',
  },
  {
    name: 'Glass Dunes', biome: 'Desert', track: 'Glass Static', bpm: 140,
    style: 'Half-time trap', groove: 'trap', root: 45,
    colors: ['#563e35', '#765442', '#966b4e', '#a27654', '#c29165', '#e4b379', '#f1ce89'],
    plants: ['swarm', 'swarm', 'spawner', 'stalk', 'healer', 'stalk'],
    discovery: 'A buried transmitter recorded the first infected bloom. The plant was responding to a pulse coming from somewhere else.',
  },
  {
    name: 'Frostline Barrens', biome: 'Tundra', track: 'Soft Permafrost', bpm: 94,
    style: 'R&B', groove: 'soul', root: 41,
    colors: ['#223340', '#3f5462', '#506575', '#627788', '#77919b', '#adc2c8', '#d8e7df'],
    plants: ['tank', 'swarm', 'swarm', 'stalk', 'healer', 'healer', 'swarm'],
    discovery: 'Frozen samples hold a signal that breaks the infection’s rhythm. Its fingerprint matches a ginkgo specimen missing from the seed vault.',
  },
  {
    name: 'Aurora Shelf', biome: 'Arctic', track: 'Beneath the Aurora', bpm: 122,
    style: 'Electro', groove: 'electro', root: 48,
    colors: ['#253d53', '#3d596b', '#577a89', '#7393a0', '#94b8bf', '#b6d4d3', '#dceae4'],
    plants: ['tank', 'swarm', 'swarm', 'spawner', 'stalk', 'stalk', 'healer'],
    discovery: 'A damaged vault log names the Cinder Canopy as the ginkgo’s last known location. The entry is dated three days before the outbreak.',
  },
  {
    name: 'Cinder Canopy', biome: 'Jungle', track: 'Canopy Pressure', bpm: 126,
    style: 'Industrial rock', groove: 'rock', root: 46,
    colors: ['#163731', '#29543d', '#3b6446', '#4f7250', '#7c8a51', '#9ab962', '#e0cc77'],
    plants: ['tank', 'tank', 'swarm', 'swarm', 'spawner', 'spawner', 'stalk', 'healer'],
    discovery: 'The vault crew transplanted the tree above a natural fissure. A nearby root is still alive and descends through the bedrock to the sea.',
  },
  {
    name: 'Midnight Trench', biome: 'Deep ocean', track: 'Below All Light', bpm: 98,
    style: 'Downtempo hip-hop', groove: 'hiphop', root: 38,
    colors: ['#132739', '#223e50', '#304c5e', '#426075', '#538297', '#6da8a9', '#9ed2c4'],
    plants: ['tank', 'swarm', 'swarm', 'spawner', 'spawner', 'healer', 'stalk', 'stalk'],
    discovery: 'The root runs through a flooded research station. Inside, a maintenance map marks a sealed grove on higher ground.',
  },
  {
    name: 'The Hidden Grove', biome: 'Ginkgo sanctuary', track: 'Heartwood', bpm: 116,
    style: 'Electro rock', groove: 'rock', root: 43,
    colors: ['#292e24', '#3d4b32', '#4f5b39', '#677044', '#988a4d', '#c6ac5e', '#f0d779'],
    plants: ['guardian', 'swarm', 'swarm', 'swarm', 'healer', 'stalk'],
  },
];

const enemyKinds = {
  tank: { hp: 88, speed: 23, radius: 12, reach: 23, windup: .6, recovery: 1.4 },
  swarm: { hp: 21, speed: 54, radius: 6, reach: 12, windup: .25, recovery: .85 },
  spawner: { hp: 62, speed: 15, radius: 10, reach: 15, windup: .46, recovery: 1.35, ability: 4.6 },
  healer: { hp: 51, speed: 28, radius: 8, reach: 14, windup: .4, recovery: 1.14, ability: 3.8 },
  stalk: { hp: 42, speed: 22, radius: 8, reach: 146, windup: .56, recovery: 1.55 },
  guardian: { hp: 235, speed: 33, radius: 15, reach: 36, windup: .68, recovery: 1.35, ability: 5.4 },
};

const parts = {
  barrel: [
    { name: 'Split barrel', description: 'Fires three bolts in a spread. Separate bolts can hit the same target.', mode: 'spread' },
    { name: 'Long bore', description: 'Bolts travel farther and pierce up to three plants.', mode: 'pierce' },
    { name: 'Whorl barrel', description: 'Fires a strong forward bolt and two bolts behind you.', mode: 'whorl' },
  ],
  core: [
    { name: 'Ember core', description: 'Bolts burn their targets over two seconds.', mode: 'burn' },
    { name: 'Rime core', description: 'Bolts slow hostile movement for two seconds.', mode: 'slow' },
    { name: 'Arc core', description: 'An on-beat hit sends a shock to one nearby plant.', mode: 'arc' },
  ],
  grip: [
    { name: 'Echo grip', description: 'Widens the timing window for on-beat strikes.', mode: 'wide' },
    { name: 'Downbeat grip', description: 'A strike on the first beat of a bar deals extra damage.', mode: 'downbeat' },
    { name: 'Cadence grip', description: 'Every fourth consecutive on-beat strike restores one vital.', mode: 'cadence' },
  ],
};

const bounds = { left: 17, right: 463, top: 32, bottom: 243 };
const clamp = (value, low, high) => Math.min(high, Math.max(low, value));
const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
const randomBetween = (low, high) => low + Math.random() * (high - low);
const angleTo = (a, b) => Math.atan2(b.y - a.y, b.x - a.x);
