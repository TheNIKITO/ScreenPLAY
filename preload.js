const { contextBridge, ipcRenderer, webUtils } = require('electron');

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
  // Arquivos grandes do chat (big-files.js). O caminho sai do próprio arquivo que a pessoa escolheu:
  // a página não tem como oferecer um arquivo que ninguém escolheu.
  bigOffer: (file, key) => ipcRenderer.invoke('tav:big-offer', webUtils.getPathForFile(file), String(key)),
  bigShare: (id, fid, info) => ipcRenderer.invoke('tav:big-share', id, fid, info),
  bigUnshare: (fid) => ipcRenderer.invoke('tav:big-unshare', fid),
  bigGot: (fid, uid, name) => ipcRenderer.invoke('tav:big-got', fid, uid, name),
  bigRead: (fid, at, len) => ipcRenderer.invoke('tav:big-read', fid, at, len),
  bigList: (uid) => ipcRenderer.invoke('tav:big-list', uid),
  bigSave: (info) => ipcRenderer.invoke('tav:big-save', info),
  bigWrite: (fid, seg, bytes) => ipcRenderer.invoke('tav:big-write', fid, seg, bytes),
  bigFinish: (fid) => ipcRenderer.invoke('tav:big-finish', fid),
  bigDrop: (fid) => ipcRenderer.invoke('tav:big-drop', fid),
  bigMoving: (n) => ipcRenderer.send('tav:big-moving', n),
  onBigProgress: (cb) => listen('tav:big-progress', cb),
  onSplash: (cb) => listen('tav:splash', cb),
  onUpdateReady: (cb) => listen('tav:update-ready', cb),
  restartToUpdate: () => ipcRenderer.send('tav:restart-update'),
  // Fechando a janela: a página avisa "offline" e libera (ou o app fecha sozinho em 1,5 s).
  onClosing: (cb) => listen('tav:closing', cb),
  canClose: () => ipcRenderer.send('tav:can-close'),
  // Tem arquivo grande no meio do caminho: a página pergunta antes de fechar.
  onCloseAsk: (cb) => listen('tav:close-ask', cb),
  closeAnswer: (yes) => ipcRenderer.send('tav:close-answer', !!yes),
  // Links para o OBS (Fonte de navegador): endereço, recados da página do OBS e respostas.
  obsInfo: () => ipcRenderer.invoke('tav:obs-info'),
  onObs: (cb) => listen('tav:obs', cb),
  obsSend: (sid, msg) => ipcRenderer.send('tav:obs-send', String(sid), msg),
});
