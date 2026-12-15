// Content scripts can't use static imports, so load the module graph from here.
// It still runs in the extension's isolated world, with access to chrome.storage.
import(chrome.runtime.getURL('modules/main.js'));
