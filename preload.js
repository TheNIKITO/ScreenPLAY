const { contextBridge, ipcRenderer } = require('electron');

// Liga um ouvinte e devolve a função que desliga.
function listen(channel, cb) {
  const handler = (_e, data) => cb(data);
  ipcRenderer.on(channel, handler);
  return () => ipcRenderer.removeListener(channel, handler);
}

// Só o mínimo que as páginas precisam: telas/janelas, som por app, monitor ligado e atualizações.
contextBridge.exposeInMainWorld('tav', {
  sources: () => ipcRenderer.invoke('tav:sources'),
  select: (id, withAudio) => ipcRenderer.invoke('tav:select', id, withAudio),
  keepAwake: (on) => ipcRenderer.send('tav:awake', !!on),
  sharing: (on) => ipcRenderer.send('tav:sharing', !!on),
  audioStart: (opts) => ipcRenderer.invoke('tav:audio-start', opts),
  audioStop: () => ipcRenderer.invoke('tav:audio-stop'),
  onPcm: (cb) => listen('tav:pcm', cb),
  onAudioEnded: (cb) => listen('tav:audio-ended', cb),
  version: () => ipcRenderer.invoke('tav:version'),
  hardware: () => ipcRenderer.invoke('tav:hardware'),
  presence: (state) => ipcRenderer.send('tav:presence', state),
  settingsGet: () => ipcRenderer.invoke('tav:settings-get'),
  devFlags: () => ipcRenderer.invoke('tav:dev-flags'),
  idleState: (secs) => ipcRenderer.invoke('tav:idle-state', secs),
  settingsSet: (patch) => ipcRenderer.invoke('tav:settings-set', patch),
  checkUpdate: () => ipcRenderer.invoke('tav:check-update'),
  openReleases: () => ipcRenderer.send('tav:open-releases'),
  openLink: (url) => ipcRenderer.send('tav:open-link', String(url)),
  linkPreview: (url) => ipcRenderer.invoke('tav:link-preview', String(url)),
  saveFile: (name, bytes) => ipcRenderer.invoke('tav:save-file', String(name), bytes),
  showFile: (file) => ipcRenderer.send('tav:show-file', String(file)),
  onSplash: (cb) => listen('tav:splash', cb),
  onUpdateReady: (cb) => listen('tav:update-ready', cb),
  restartToUpdate: () => ipcRenderer.send('tav:restart-update'),
  // Fechando a janela: a página avisa "offline" e libera (ou o app fecha sozinho em 1,5 s).
  onClosing: (cb) => listen('tav:closing', cb),
  canClose: () => ipcRenderer.send('tav:can-close'),
  // Links para o OBS (Fonte de navegador): endereço, recados da página do OBS e respostas.
  obsInfo: () => ipcRenderer.invoke('tav:obs-info'),
  onObs: (cb) => listen('tav:obs', cb),
  obsSend: (sid, msg) => ipcRenderer.send('tav:obs-send', String(sid), msg),
});
