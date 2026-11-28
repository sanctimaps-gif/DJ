/**
 * NEXUS DJ — Electron main process.
 * Security: contextIsolation on, nodeIntegration off, sandboxed renderer,
 * strict CSP, navigation / new windows blocked, validated IPC only.
 */
import { app, BrowserWindow, dialog, ipcMain, Menu, net, protocol, session, shell } from 'electron';
import { existsSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { EngineBridge } from './engine-bridge';
import { isSafeArtworkHash, validateRequest } from './ipc-validate';

const isDev = !!process.env.VITE_DEV_SERVER_URL;
const testMode = process.env.NEXUS_TEST_MODE === '1';
if (process.env.NEXUS_USER_DATA) app.setPath('userData', process.env.NEXUS_USER_DATA);

protocol.registerSchemesAsPrivileged([{ scheme: 'nexus-art', privileges: { standard: true, secure: true, supportFetchAPI: true } }]);

let win: BrowserWindow | null = null;
let engine: EngineBridge | null = null;

function engineBinary(): string {
  const exe = process.platform === 'win32' ? 'nexus-engine.exe' : 'nexus-engine';
  if (app.isPackaged) return path.join(process.resourcesPath, 'bin', exe);
  const candidates = [
    path.join(__dirname, '..', 'resources', 'bin', exe),
    path.join(__dirname, '..', '..', 'engine', 'target', 'release', exe),
    path.join(__dirname, '..', '..', 'engine', 'target', 'debug', exe),
  ];
  return candidates.find((c) => existsSync(c)) ?? candidates[0];
}

const dataDir = () => path.join(app.getPath('userData'), 'data');

function send(channel: string, ...args: unknown[]) {
  if (win && !win.isDestroyed()) win.webContents.send(channel, ...args);
}

function createWindow() {
  win = new BrowserWindow({
    width: 1680,
    height: 1000,
    minWidth: 1180,
    minHeight: 720,
    backgroundColor: '#05060a',
    title: 'NEXUS DJ',
    show: false,
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      webSecurity: true,
      spellcheck: false,
      backgroundThrottling: false,
    },
  });
  win.once('ready-to-show', () => win?.show());
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  win.webContents.on('will-navigate', (e, url) => {
    if (!url.startsWith(process.env.VITE_DEV_SERVER_URL ?? 'file://')) e.preventDefault();
  });
  win.on('enter-full-screen', () => send('window:fullscreen', true));
  win.on('leave-full-screen', () => send('window:fullscreen', false));
  if (isDev) void win.loadURL(process.env.VITE_DEV_SERVER_URL!);
  else void win.loadFile(path.join(__dirname, '..', 'dist', 'index.html'));
}

function setupIpc() {
  ipcMain.handle('engine:request', async (e, cmd: unknown, args: unknown) => {
    if (e.senderFrame !== win?.webContents.mainFrame) throw new Error('origine refusée');
    const v = validateRequest(cmd, args, testMode);
    if (!engine) throw new Error('moteur indisponible');
    return engine.request(v.cmd, v.args);
  });
  ipcMain.handle('engine:info', () => ({ ready: engine?.lastReady ?? null, testMode, platform: process.platform, version: app.getVersion() }));
  ipcMain.handle('dialog:openFolder', async (_e, title: unknown) => {
    const r = await dialog.showOpenDialog(win!, { title: typeof title === 'string' ? title : 'Choisir un dossier', properties: ['openDirectory'] });
    return r.canceled ? null : r.filePaths[0];
  });
  ipcMain.handle('dialog:openFiles', async () => {
    const r = await dialog.showOpenDialog(win!, {
      title: 'Importer des morceaux',
      properties: ['openFile', 'multiSelections'],
      filters: [{ name: 'Audio', extensions: ['mp3', 'wav', 'flac', 'aif', 'aiff', 'm4a', 'aac', 'mp4', 'ogg'] }],
    });
    return r.canceled ? [] : r.filePaths;
  });
  ipcMain.handle('dialog:saveBackup', async () => {
    const r = await dialog.showSaveDialog(win!, {
      title: 'Sauvegarder la bibliothèque',
      defaultPath: `nexus-dj-backup-${new Date().toISOString().slice(0, 10)}.nxdb`,
      filters: [{ name: 'Sauvegarde NEXUS DJ', extensions: ['nxdb', 'db'] }],
    });
    return r.canceled ? null : r.filePath;
  });
  ipcMain.handle('dialog:openBackup', async () => {
    const r = await dialog.showOpenDialog(win!, { title: 'Restaurer une sauvegarde', properties: ['openFile'], filters: [{ name: 'Sauvegarde NEXUS DJ', extensions: ['nxdb', 'db'] }] });
    return r.canceled ? null : r.filePaths[0];
  });
  ipcMain.handle('dialog:confirm', async (_e, message: unknown, detail: unknown) => {
    const r = await dialog.showMessageBox(win!, { type: 'question', buttons: ['Annuler', 'Confirmer'], defaultId: 1, cancelId: 0, message: String(message ?? ''), detail: String(detail ?? '') });
    return r.response === 1;
  });
  ipcMain.handle('window:toggleFullscreen', () => {
    if (win) win.setFullScreen(!win.isFullScreen());
    return win?.isFullScreen() ?? false;
  });
  ipcMain.handle('shell:showItem', (_e, p: unknown) => {
    if (typeof p === 'string' && path.isAbsolute(p) && existsSync(p)) shell.showItemInFolder(p);
  });
  ipcMain.handle('app:paths', () => ({ userData: app.getPath('userData'), data: dataDir(), music: app.getPath('music'), home: app.getPath('home') }));
  ipcMain.handle('app:openLogs', () => shell.openPath(path.join(app.getPath('userData'), 'logs')));
}

function setupArtworkProtocol() {
  protocol.handle('nexus-art', (req) => {
    const hash = new URL(req.url).hostname;
    if (!isSafeArtworkHash(hash)) return new Response('bad request', { status: 400 });
    const dir = path.join(dataDir(), 'cache', 'artwork');
    let file: string | undefined;
    try {
      file = readdirSync(dir).find((f) => f.startsWith(hash + '.'));
    } catch {
      /* no cache yet */
    }
    if (!file) return new Response('not found', { status: 404 });
    return net.fetch(pathToFileURL(path.join(dir, file)).toString());
  });
}

app.whenReady().then(() => {
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      ...(process.platform === 'darwin' ? [{ role: 'appMenu' as const }] : []),
      { label: 'Affichage', submenu: [{ role: 'togglefullscreen', label: 'Plein écran' }, { role: 'resetZoom' }, { role: 'zoomIn' }, { role: 'zoomOut' }, ...(isDev || testMode ? [{ role: 'toggleDevTools' as const }] : [])] },
      { label: 'Fenêtre', submenu: [{ role: 'minimize', label: 'Réduire' }, { role: 'close', label: 'Fermer' }] },
    ]),
  );
  session.defaultSession.setPermissionRequestHandler((_wc, _perm, cb) => cb(false));
  setupArtworkProtocol();
  setupIpc();
  engine = new EngineBridge({
    binary: process.env.NEXUS_ENGINE_BIN ?? engineBinary(),
    dataDir: dataDir(),
    nullAudio: process.env.NEXUS_NULL_AUDIO === '1',
    logDir: path.join(app.getPath('userData'), 'logs'),
    onEvent: (name, data) => send('engine:event', name, data),
    onState: (state, info) => send('engine:state', state, info ?? ''),
  });
  engine.start();
  createWindow();
});

let quitting = false;
app.on('before-quit', (e) => {
  if (quitting || !engine) return;
  e.preventDefault();
  quitting = true;
  void engine.stop().finally(() => app.quit());
});
app.on('window-all-closed', () => app.quit());

process.on('uncaughtException', (err) => {
  console.error('uncaught', err);
});
