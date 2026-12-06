const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('electronAPI', {
  shutdownComputer: (seconds) => ipcRenderer.invoke('shutdown-computer', seconds),
  cancelShutdown: () => ipcRenderer.invoke('cancel-shutdown')
});