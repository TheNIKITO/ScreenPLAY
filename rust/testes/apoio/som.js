// Sons do app atual calculados pelo navegador, sem tocar nada (OfflineAudioContext) e sem janela visível.
const { app, BrowserWindow } = require('electron');
const fs = require('fs'), path = require('path');
app.setPath('userData', path.join(__dirname, 'perfil'));
app.commandLine.appendSwitch('mute-audio');
const src = fs.readFileSync(process.argv[process.argv.length - 1], 'utf8');
const table = src.slice(src.indexOf('const SFX = {'), src.indexOf('function sfx(name)'));
app.whenReady().then(async () => {
  const w = new BrowserWindow({ show: false, skipTaskbar: true });
  await w.loadURL('about:blank');
  const r = await w.webContents.executeJavaScript(`(async () => {
    ${table}
    const out = {};
    for (const name of ['join', 'leave', 'live', 'liveEnd', 'viewer', 'message']) {
      const c = new OfflineAudioContext(1, 48000, 48000);
      for (const [freq, at, dur] of SFX[name]) {
        const osc = c.createOscillator(), gain = c.createGain(), now = 0;
        osc.type = name === 'join' || name === 'leave' ? 'triangle' : 'sine';
        osc.frequency.value = freq;
        gain.gain.setValueAtTime(0.0001, now + at);
        gain.gain.exponentialRampToValueAtTime(0.16, now + at + 0.015);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + at + dur);
        osc.connect(gain).connect(c.destination);
        osc.start(now + at); osc.stop(now + at + dur + 0.05);
      }
      out[name] = Array.from((await c.startRendering()).getChannelData(0));
    }
    return out;
  })()`);
  Object.values(r).forEach((v, i) => fs.writeFileSync(path.join(__dirname, '..', 'img', `som${i}.f32`), Buffer.from(Float32Array.from(v).buffer)));
  console.log('sons ok'); app.exit(0);
});
setTimeout(() => app.exit(2), 25000);
