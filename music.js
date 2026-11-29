'use strict';

class ExpeditionMusic {
  constructor() {
    this.context = null;
    this.muted = false;
    this.start = 0;
    this.nextStep = 0;
  }

  unlock() {
    const Audio = window.AudioContext || window.webkitAudioContext;
    if (!Audio) return;
    if (!this.context) {
      try {
        this.context = new Audio();
        this.master = this.context.createGain();
        this.master.gain.value = this.muted ? 0 : .32;
        this.master.connect(this.context.destination);
        this.noise = this.context.createBuffer(1, this.context.sampleRate / 4, this.context.sampleRate);
        const samples = this.noise.getChannelData(0);
        for (let i = 0; i < samples.length; i++) samples[i] = Math.random() * 2 - 1;
      } catch {
        this.context = null;
        return;
      }
    }
    if (this.context.state !== 'running') this.context.resume().catch(() => {});
  }

  setMuted(muted) {
    this.muted = muted;
    if (this.context) this.master.gain.setTargetAtTime(muted ? 0 : .32, this.context.currentTime, .015);
  }

  begin(region, offset = 0) {
    this.stop();
    this.region = region;
    this.period = 60 / region.bpm;
    this.start = performance.now() / 1000 + (offset ? -offset : .20);
    this.nextStep = Math.max(0, Math.ceil(offset / (this.period / 4)));
    if (this.context) {
      this.channel = this.context.createGain();
      this.channel.connect(this.master);
    }
  }

  stop() {
    if (this.channel) {
      this.channel.disconnect();
      this.channel = null;
    }
  }

  elapsed(now) {
    return now - this.start;
  }

  timing(now) {
    const pulse = this.elapsed(now) / this.period;
    const beat = Math.max(0, Math.round(pulse));
    return { beat, error: Math.abs(pulse - beat) * this.period, phase: Math.max(0, pulse) % 1 };
  }

  tick(now) {
    if (this.context?.state !== 'running' || !this.channel) return;
    const interval = this.period / 4;
    const elapsed = this.elapsed(now);
    const latency = Math.min(.11, (this.context.baseLatency || 0) + (this.context.outputLatency || 0));
    const timeline = elapsed + latency;
    this.nextStep = Math.max(this.nextStep, Math.ceil((timeline - .02) / interval));
    // Schedule ahead on the audio clock so a slow frame does not move the beat.
    while (this.nextStep * interval < timeline + .12) {
      const when = this.context.currentTime + Math.max(.002, this.nextStep * interval - timeline);
      this.playStep(this.nextStep++, when);
    }
  }

  tone(when, notes, duration, volume, type, out = this.channel) {
    if (!out) return;
    for (const note of notes) {
      const oscillator = this.context.createOscillator();
      const envelope = this.context.createGain();
      oscillator.type = type;
      oscillator.frequency.value = 440 * 2 ** ((note - 69) / 12);
      envelope.gain.setValueAtTime(.0001, when);
      envelope.gain.exponentialRampToValueAtTime(volume / notes.length, when + .009);
      envelope.gain.exponentialRampToValueAtTime(.0001, when + duration);
      oscillator.connect(envelope).connect(out);
      oscillator.start(when);
      oscillator.stop(when + duration + .015);
    }
  }

  percussion(when, frequency, duration, volume) {
    const source = this.context.createBufferSource();
    const filter = this.context.createBiquadFilter();
    const envelope = this.context.createGain();
    source.buffer = this.noise;
    filter.type = 'highpass';
    filter.frequency.value = frequency;
    envelope.gain.setValueAtTime(volume, when);
    envelope.gain.exponentialRampToValueAtTime(.001, when + duration);
    source.connect(filter).connect(envelope).connect(this.channel);
    source.start(when);
    source.stop(when + duration);
  }

  kick(when, volume) {
    const oscillator = this.context.createOscillator();
    const envelope = this.context.createGain();
    oscillator.frequency.setValueAtTime(131, when);
    oscillator.frequency.exponentialRampToValueAtTime(42, when + .13);
    envelope.gain.setValueAtTime(volume, when);
    envelope.gain.exponentialRampToValueAtTime(.001, when + .21);
    oscillator.connect(envelope).connect(this.channel);
    oscillator.start(when);
    oscillator.stop(when + .22);
  }

  playStep(step, when) {
    const position = step % 16;
    const phrase = Math.floor(step / 16) % 4;
    const { groove, root } = this.region;
    const barRoot = root + [0, -2, -5, 3][phrase];
    const rock = groove === 'rock';
    const trap = groove === 'trap';
    const electro = groove === 'electro';
    const soft = groove === 'soul' || groove === 'hiphop';
    const kickSteps = trap ? [0, 6, 11, 14] : soft ? [0, 3, 8, 11] : [0, 4, 8, 12];
    if (kickSteps.includes(position)) this.kick(when, position === 0 ? .74 : .51);
    if (position === 8 && trap || !trap && (position === 4 || position === 12)) this.percussion(when, 930, .14, .27);
    if (position % 2 === 0 || trap && position >= 13) this.percussion(when, 6150, .045, position % 4 === 0 ? .13 : .08);
    if (position % 4 === 0) this.tone(when, [root + 48 + (position === 0 ? 5 : 0)], .065, .063, 'sine');
    if ([0, 3, 6, 8, 11, 14].includes(position)) {
      const bass = barRoot + (position === 14 ? 7 : 0) - (trap ? 12 : 0);
      this.tone(when, [bass], trap ? .39 : .18, .21, trap ? 'sine' : 'triangle');
    }
    if (rock && [0, 3, 6, 10, 12].includes(position)) {
      this.tone(when, [barRoot, barRoot + 7, barRoot + 12], .105, .068, 'sawtooth');
    }
    if (soft && (position === 0 || position === 9)) {
      this.tone(when, [barRoot + 12, barRoot + 15, barRoot + 19, barRoot + 22], .37, .14, 'triangle');
    }
    if ((electro || trap) && [2, 5, 9, 13].includes(position)) {
      this.tone(when, [barRoot + 24 + [0, 3, 7, 10][phrase]], .14, .105, 'triangle');
    }
  }

  strike(onBeat) {
    if (this.context?.state !== 'running') return;
    const when = this.context.currentTime + .003;
    this.tone(when, onBeat ? [67, 79] : [48], .11, onBeat ? .10 : .045, 'triangle', this.master);
  }
}
