const enabled = document.getElementById('enabled');
const status = document.getElementById('status');

chrome.storage.sync.get({ enabled: true }).then((stored) => { enabled.checked = stored.enabled; });
enabled.addEventListener('change', () => chrome.storage.sync.set({ enabled: enabled.checked }));

document.getElementById('show').addEventListener('click', async () => {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  try {
    await chrome.tabs.sendMessage(tab.id, { type: 'show' });
    window.close();
  } catch {
    status.textContent = 'Open a YouTube video first. If one is already open, refresh the page.';
    status.hidden = false;
  }
});
