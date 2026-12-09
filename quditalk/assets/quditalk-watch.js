(() => {
  "use strict";

  const video = document.getElementById("broadcast");
  const empty = document.getElementById("screen-empty");
  const live = document.getElementById("live-state");
  const title = document.getElementById("broadcast-title");
  const detail = document.getElementById("broadcast-detail");
  const grid = document.getElementById("episode-grid");
  const count = document.getElementById("episode-count");

  let hls = null;
  let selectedArchiveEpisode = false;

  function playSource(url) {
    if (hls) {
      hls.destroy();
      hls = null;
    }
    video.removeAttribute("src");

    if (/\.m3u8($|\?)/i.test(url) && !video.canPlayType("application/vnd.apple.mpegurl")) {
      if (window.Hls && Hls.isSupported()) {
        hls = new Hls({ enableWorker: true, lowLatencyMode: true });
        hls.loadSource(url);
        hls.attachMedia(video);
        return;
      }
    }

    video.src = url;
    video.load();
  }

  function showState(isLive, label) {
    live.classList.toggle("is-live", isLive);
    live.replaceChildren();
    const dot = document.createElement("i");
    live.append(dot, document.createTextNode(" " + label));
  }

  function playEpisode(episode) {
    if (!episode.video_url) return;
    selectedArchiveEpisode = true;
    playSource(episode.video_url);
    video.dataset.source = episode.video_url;
    empty.hidden = true;
    showState(false, "EPISODE");
    title.textContent = episode.title || "QudiTalk";
    detail.textContent = [episode.guest, episode.date].filter(Boolean).join(" · ");
    video.play().catch(() => {});
    video.scrollIntoView({ behavior: "smooth", block: "center" });
  }

  function renderEpisodes(episodes) {
    count.textContent = episodes.length + " EPISODE" + (episodes.length === 1 ? "" : "S");
    grid.replaceChildren();

    if (!episodes.length) {
      const note = document.createElement("p");
      note.className = "qt-empty-note";
      note.textContent = "The archive is ready for its first conversation. Published episodes will appear here.";
      grid.append(note);
      return;
    }

    for (const episode of episodes) {
      const card = document.createElement("article");
      card.className = "episode-card";

      const button = document.createElement("button");
      button.type = "button";

      const thumbnail = document.createElement("span");
      thumbnail.className = "episode-thumb";
      if (episode.poster) {
        const image = document.createElement("img");
        image.src = episode.poster;
        image.alt = "";
        thumbnail.append(image);
      } else {
        thumbnail.textContent = "τ";
      }

      const name = document.createElement("strong");
      name.textContent = episode.title || "QudiTalk conversation";
      const meta = document.createElement("small");
      meta.textContent = [episode.guest, episode.date].filter(Boolean).join(" · ");

      button.append(thumbnail, name, meta);
      button.addEventListener("click", () => playEpisode(episode));
      card.append(button);
      grid.append(card);
    }
  }

  async function load() {
    try {
      const response = await fetch("./media.json?ts=" + Date.now(), { cache: "no-store" });
      if (!response.ok) throw Error("Media manifest unavailable");

      const data = await response.json();
      const liveBroadcast = data.live && data.live.hls_url ? data.live : null;
      const featured = data.featured && data.featured.video_url ? data.featured : null;

      // A live broadcast always takes priority. Otherwise, do not interrupt an
      // archive episode that the viewer deliberately selected.
      if (liveBroadcast) {
        selectedArchiveEpisode = false;
        const url = liveBroadcast.hls_url;
        if (video.dataset.source !== url) {
          playSource(url);
          video.dataset.source = url;
        }
        empty.hidden = true;
        title.textContent = liveBroadcast.title || "QudiTalk · Broadcast";
        detail.textContent = liveBroadcast.detail || "τQDhub · QudiTalk";
        showState(true, "LIVE NOW");
      } else if (!selectedArchiveEpisode && featured) {
        const url = featured.video_url;
        if (video.dataset.source !== url) {
          playSource(url);
          video.dataset.source = url;
        }
        empty.hidden = true;
        title.textContent = featured.title || "QudiTalk · Featured conversation";
        detail.textContent = featured.detail || "τQDhub · QudiTalk";
        showState(false, "FEATURED");
      } else if (!selectedArchiveEpisode && !featured) {
        if (video.dataset.source) {
          if (hls) {
            hls.destroy();
            hls = null;
          }
          video.pause();
          video.removeAttribute("src");
          video.load();
          delete video.dataset.source;
        }
        empty.hidden = false;
        showState(false, "NOT LIVE");
        title.textContent = "QudiTalk · Broadcast channel";
        detail.textContent = "Premiere · First week of January 2027";
      }

      renderEpisodes(Array.isArray(data.episodes) ? data.episodes : []);
    } catch (error) {
      console.warn("QudiTalk media manifest unavailable", error);
    }
  }

  load();
  setInterval(load, 20000);
})();