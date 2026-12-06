const { app, BrowserWindow } = require('electron');
const path = require('path');
const url = require('url');
const { exec } = require('child_process');

let mainWindow;

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 450,
    height: 600,
    webPreferences: {
      nodeIntegration: true,
      contextIsolation: false
    },
    icon: path.join(__dirname, 'icon.ico')
  });

  const startUrl = process.env.ELECTRON_START_URL || url.format({
    pathname: path.join(__dirname, '../out/index.html'),
    protocol: 'file:',
    slashes: true
  });
  
  mainWindow.loadURL(startUrl);
  mainWindow.setMenu(null);

  mainWindow.on('closed', function () {
    mainWindow = null;
  });
}

app.on('ready', createWindow);

app.on('window-all-closed', function () {
  if (process.platform !== 'darwin') {
    app.quit();
  }
});

app.on('activate', function () {
  if (mainWindow === null) {
    createWindow();
  }
});

// Thêm các API để tắt máy
global.shutdownComputer = (seconds) => {
  try {
    const command = process.platform === 'win32' 
      ? `shutdown /s /t ${seconds}` 
      : `shutdown -h +${Math.ceil(seconds / 60)}`;
    
    exec(command);
    return true;
  } catch (error) {
    console.error('Shutdown failed:', error);
    return false;
  }
};

global.cancelShutdown = () => {
  try {
    const command = process.platform === 'win32' 
      ? 'shutdown /a' 
      : 'shutdown -c';
    
    exec(command);
    return true;
  } catch (error) {
    console.error('Cancel shutdown failed:', error);
    return false;
  }
};