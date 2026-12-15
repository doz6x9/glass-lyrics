// The only place that talks to the network, and only to LRCLIB.
const API = 'https://lrclib.net/api';

async function getJson(path, retry = true) {
  const response = await fetch(API + path, { signal: AbortSignal.timeout(15000) });
  if (response.status === 404) return null;
  if (retry && (response.status === 429 || response.status >= 500)) {
    await new Promise((resolve) => setTimeout(resolve, 1500));
    return getJson(path, false);
  }
  if (!response.ok) throw new Error(`LRCLIB returned ${response.status}`);
  return response.json();
}

chrome.runtime.onMessage.addListener((message, _sender, reply) => {
  let path;
  if (message.type === 'search') path = `/search?${new URLSearchParams(message.params)}`;
  else if (message.type === 'get') path = `/get/${encodeURIComponent(message.id)}`;
  else return false;
  getJson(path).then(
    (data) => reply({ data }),
    (error) => reply({ error: String(error.message || error) })
  );
  return true; // the reply comes later
});

chrome.commands.onCommand.addListener((command, tab) => {
  if (command !== 'toggle-lyrics' || !tab?.id) return;
  // Rejects on pages without the overlay, which is fine.
  chrome.tabs.sendMessage(tab.id, { type: 'toggle' }).catch(() => {});
});
