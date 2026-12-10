import { icon } from './icons.js';

export function clock(seconds, fraction = false) {
  if (!Number.isFinite(seconds)) return '–';
  const rounded = Math.floor(seconds * 1000);
  const hh = Math.floor(rounded / 3600000);
  const mm = String(Math.floor(rounded / 60000) % 60).padStart(2, '0');
  const ss = String(Math.floor(rounded / 1000) % 60).padStart(2, '0');
  const ms = fraction ? '.' + String(rounded % 1000).padStart(3, '0') : '';
  return (hh ? hh + ':' : '') + mm + ':' + ss + ms;
}

export class Player {
  constructor(node, audio, notify, button, escape) {
    Object.assign(this, { node, audio, notify, button, escape });
    this.asset = null;
    this.peaks = [];
    this.request = null;
    this.status = '';
    this.decoded = new Map();
    audio.volume = Number(localStorage.getItem('voice-volume') ?? 0.8);
    for (const event of ['timeupdate', 'durationchange', 'seeking', 'play', 'pause', 'ended']) {
      audio.addEventListener(event, () => this.update());
    }
    audio.addEventListener('error', () => {
      if (this.asset) this.notify('Не удалось открыть аудио.', true);
    });
    this.observer = new ResizeObserver(() => this.draw());
  }

  mount() {
    this.observer.disconnect();
    this.node.innerHTML = `
      <div class="transport">
        <div class="actions">
          ${this.button('skip', 'Начало записи', 'player-start', '', !this.asset)}
          ${this.button('play', 'Воспроизвести / пауза · Space', 'player-play', '', !this.asset)}
          ${this.button('stop', 'Остановить', 'player-stop', '', !this.asset)}
          ${this.button('repeat', 'Повтор', 'player-loop', '', !this.asset)}
        </div>
        <span class="transport-title" title="${this.escape(this.asset?.title ?? '')}">${this.escape(this.asset?.title ?? 'Запись не выбрана')}</span>
        <div class="actions">
          <span class="time-readout"><b id="player-time">00:00.000</b> / <span id="player-duration">–</span></span>
          <span class="volume-label" title="Громкость">${icon('volume')}</span>
          <input class="volume" type="range" min="0" max="1" step=".01" value="${this.audio.volume}" aria-label="Громкость">
        </div>
      </div>
      <div class="wave-frame">
        <div class="wave-ruler" id="wave-ruler"></div>
        <canvas tabindex="0" aria-label="Волна аудио. Стрелки вправо и влево перематывают на две секунды"></canvas>
        <div class="wave-note"></div>
      </div>`;
    const canvas = this.node.querySelector('canvas');
    this.observer.observe(canvas);
    canvas.addEventListener('pointerdown', (event) => {
      if (!Number.isFinite(this.audio.duration)) return;
      const rect = canvas.getBoundingClientRect();
      this.audio.currentTime = Math.min(1, Math.max(0, (event.clientX - rect.x) / rect.width)) * this.audio.duration;
    });
    canvas.addEventListener('keydown', (event) => {
      if (!Number.isFinite(this.audio.duration) || !['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
      event.preventDefault();
      this.audio.currentTime = Math.min(this.audio.duration, Math.max(0, this.audio.currentTime + (event.key === 'ArrowLeft' ? -2 : 2)));
    });
    this.node.querySelector('.volume').addEventListener('input', (event) => {
      this.audio.volume = Number(event.target.value);
      localStorage.setItem('voice-volume', event.target.value);
    });
    this.update();
  }

  async load(asset, play = true, resume = false) {
    const same = asset.url === this.asset?.url;
    const time = this.audio.currentTime;
    this.asset = asset;
    if (same) {
      if (play) this.audio.play().catch(() => this.notify('Нажмите кнопку воспроизведения.', true));
      return;
    }
    this.request?.abort();
    const controller = new AbortController();
    this.request = controller;
    this.audio.src = asset.url;
    if (resume && time > 0) {
      this.audio.addEventListener('loadedmetadata', () => {
        if (this.asset?.url === asset.url) this.audio.currentTime = Math.min(time, this.audio.duration);
      }, { once: true });
    }
    this.peaks = this.decoded.get(asset.url) ?? [];
    this.status = this.peaks.length ? '' : 'Чтение волны…';
    this.mount();
    if (play) this.audio.play().catch(() => {});
    if (this.peaks.length) return;
    let context;
    try {
      const response = await fetch(asset.url, { signal: controller.signal });
      if (!response.ok) throw new Error('waveform');
      const buffer = await response.arrayBuffer();
      context = new AudioContext();
      const decoded = await context.decodeAudioData(buffer);
      const samples = decoded.getChannelData(0);
      const bins = Math.min(samples.length, 1800);
      const peaks = Array.from({ length: bins }, (_, index) => {
        let peak = 0;
        const end = Math.floor((index + 1) * samples.length / bins);
        for (let i = Math.floor(index * samples.length / bins); i < end; i++) peak = Math.max(peak, Math.abs(samples[i]));
        return peak;
      });
      if (this.decoded.size >= 24) this.decoded.delete(this.decoded.keys().next().value);
      this.decoded.set(asset.url, peaks);
      if (this.asset?.url === asset.url) { this.peaks = peaks; this.status = ''; this.update(); }
    } catch (error) {
      if (!controller.signal.aborted && this.asset?.url === asset.url) {
        this.status = 'Волна недоступна';
        this.update();
      }
    } finally { context?.close().catch(() => {}); }
  }

  action(action) {
    if (!this.asset) return;
    if (action === 'player-play') {
      if (this.audio.paused) this.audio.play().catch(() => this.notify('Не удалось начать воспроизведение.', true));
      else this.audio.pause();
    } else if (action === 'player-start') this.audio.currentTime = 0;
    else if (action === 'player-stop') { this.audio.pause(); this.audio.currentTime = 0; }
    else if (action === 'player-loop') { this.audio.loop = !this.audio.loop; this.update(); }
  }

  update() {
    const play = this.node.querySelector('[data-action=player-play]');
    if (!play) return;
    play.innerHTML = icon(this.audio.paused ? 'play' : 'pause');
    const loop = this.node.querySelector('[data-action=player-loop]');
    loop.classList.toggle('active', this.audio.loop);
    loop.setAttribute('aria-pressed', this.audio.loop);
    this.node.querySelector('#player-time').textContent = clock(this.audio.currentTime, true);
    this.node.querySelector('#player-duration').textContent = clock(this.audio.duration || this.asset?.duration || NaN, true);
    const ruler = this.node.querySelector('#wave-ruler');
    const duration = this.audio.duration || this.asset?.duration || 0;
    if (ruler.dataset.duration !== String(duration)) {
      ruler.dataset.duration = String(duration);
      ruler.innerHTML = duration
        ? Array.from({ length: 7 }, (_, index) => `<span>${clock(index * duration / 6, duration < 6).slice(0, 9)}</span>`).join('')
        : '<span>00:00</span><span>–</span>';
    }
    const note = this.node.querySelector('.wave-note');
    note.textContent = this.asset ? this.status : 'Выберите дубль или референс для прослушивания';
    note.hidden = Boolean(this.asset && !this.status);
    this.draw();
  }

  draw() {
    const canvas = this.node.querySelector('canvas');
    if (!canvas || canvas.clientWidth === 0) return;
    const ratio = window.devicePixelRatio || 1;
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
    }
    const ctx = canvas.getContext('2d');
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.fillStyle = '#242528';
    for (let n = 1; n < 6; n++) ctx.fillRect(Math.floor(n * width / 6), 0, 1, height);
    ctx.fillRect(0, Math.floor(height / 2), width, 1);
    if (!this.peaks.length) return;
    const progress = (this.audio.currentTime / this.audio.duration || 0) * width;
    const displayedPeak = Math.max(0.10, ...this.peaks);
    for (let i = 0; i < width; i += 2) {
      const sample = this.peaks[Math.min(this.peaks.length - 1, Math.floor(i * this.peaks.length / width))];
      const amp = Math.max(1, sample / displayedPeak * (height / 2 - 2));
      ctx.fillStyle = i <= progress ? '#efb969' : '#9a805d';
      ctx.fillRect(i, height / 2 - amp, 1, amp * 2);
    }
    ctx.fillStyle = '#f4c989';
    ctx.fillRect(Math.min(width - 1, progress), 0, 1, height);
  }
}
