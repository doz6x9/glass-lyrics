// Runs in YouTube's own world, because its player API is invisible to content
// scripts. Only answers "what is playing?", as a JSON string.
document.addEventListener('ytlg-ask', () => {
  let info = null;
  try {
    const response = document.getElementById('movie_player')?.getPlayerResponse?.();
    const details = response?.videoDetails;
    if (details) {
      info = {
        id: details.videoId,
        title: details.title || '',
        author: details.author || '',
        duration: Number(details.lengthSeconds) || 0,
        category: response.microformat?.playerMicroformatRenderer?.category || ''
      };
    }
  } catch {
    // Player not ready yet; the content script asks again.
  }
  document.dispatchEvent(new CustomEvent('ytlg-info', { detail: JSON.stringify(info) }));
});
