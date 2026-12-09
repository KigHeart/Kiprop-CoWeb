let room = null;
let egressId = null;

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const role = params.get("role") === "guest" ? "guest" : "host";
const workspace = $("host-workspace");
const hostLink = $("host-access-link");
const guestMode = role === "guest";
if (params.get("mode") === "host" || guestMode) workspace.hidden = false;
if (hostLink) hostLink.addEventListener("click", (event) => {
  event.preventDefault();
  workspace.hidden = false;
  const url = new URL(location.href);
  url.searchParams.set("mode", "host");
  history.replaceState({}, "", url);
  workspace.scrollIntoView({ behavior: "smooth", block: "start" });
});

$("room-name").value = params.get("room") || "quditalk-" + new Date().toISOString().slice(0, 10);
$("participant-name").value = params.get("name") || "";
$("api-endpoint").value = params.get("api") || "";

if (role === "guest") {
  $("publish-desk").hidden = true;
  $("host-key-field").hidden = true;
  $("copy-guest-link").hidden = true;
  $("copy-session-link").hidden = true;
  $("start-recording").hidden = true;
  $("stop-recording").hidden = true;
  $("setup-message").textContent = "You have been invited as a guest. Enter your name and join the private room.";
}

function status(message) {
  $("setup-message").textContent = message;
}

function inviteEndpoint() {
  return $("api-endpoint").value.trim().replace(/\/api\/token\/?$/, "/api/invite");
}

async function copyGuest() {
  const endpoint = $("api-endpoint").value.trim();
  const roomName = $("room-name").value.trim();
  const hostKey = $("studio-key").value;
  if (!endpoint || !hostKey || !roomName) {
    status("Enter the API endpoint, room name and host access key first.");
    return;
  }
  try {
    const response = await fetch(inviteEndpoint(), {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Studio-Key": hostKey },
      body: JSON.stringify({ room_name: roomName })
    });
    if (!response.ok) throw Error("Invite service returned HTTP " + response.status);
    const data = await response.json();
    const url = new URL(location.href);
    url.searchParams.set("room", roomName);
    url.searchParams.set("role", "guest");
    url.searchParams.set("invite", data.invite_token);
    url.searchParams.set("api", endpoint);
    url.searchParams.delete("name");
    await navigator.clipboard.writeText(url.toString());
    status("Signed guest invitation copied. It expires in 24 hours.");
  } catch (error) {
    status(error.message || "Could not create guest invitation.");
  }
}

$("copy-guest-link").addEventListener("click", copyGuest);
$("copy-session-link").addEventListener("click", copyGuest);

function getParticipantTile(identity, name) {
  let tile = $("participant-grid").querySelector('[data-identity="' + CSS.escape(identity) + '"]');
  if (tile) return tile;

  tile = document.createElement("div");
  tile.className = "participant-tile";
  tile.dataset.identity = identity;

  const label = document.createElement("span");
  label.className = "participant-name";
  label.textContent = name || identity;
  tile.append(label);

  $("participant-grid").querySelector(".stage-placeholder")?.remove();
  $("participant-grid").append(tile);
  return tile;
}

function attach(track, identity, name) {
  const tile = getParticipantTile(identity, name);
  const media = track.attach();
  media.autoplay = true;
  media.playsInline = true;

  if (track.kind === "audio") {
    // Remote audio must be attached to the DOM; otherwise participants can see
    // each other but cannot hear the conversation.
    media.className = "participant-audio";
    media.setAttribute("aria-label", "Audio from " + (name || identity));
  } else if (track.kind === "video") {
    media.className = "participant-video";
  }

  tile.append(media);
}

async function join() {
  const endpoint = $("api-endpoint").value.trim();
  const name = $("participant-name").value.trim();
  const roomName = $("room-name").value.trim();

  if (!endpoint || !name || !roomName) {
    status("Enter the API endpoint, room name and your display name.");
    return;
  }
  if (!/^https:\/\//.test(endpoint) && !endpoint.startsWith("http://localhost")) {
    status("Use an HTTPS API endpoint (localhost is allowed for development).");
    return;
  }

  $("join-room").disabled = true;
  status("Requesting a secure room token…");

  try {
    const headers = { "Content-Type": "application/json" };
    if (role === "host") {
      if (!$("studio-key").value) throw Error("The host access key is required.");
      headers["X-Studio-Key"] = $("studio-key").value;
    }

    const response = await fetch(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify({
        room_name: roomName,
        participant_name: name,
        role,
        invite_token: params.get("invite")
      })
    });
    if (!response.ok) throw Error("Token service returned HTTP " + response.status);

    const data = await response.json();
    if (!data.server_url || !data.participant_token) {
      throw Error("Token response must include server_url and participant_token.");
    }

    const LK = await import("https://esm.sh/livekit-client@2.15.6");
    room = new LK.Room({ adaptiveStream: true, dynacast: true });

    room.on(LK.RoomEvent.TrackSubscribed, (track, publication, participant) => {
      attach(track, participant.identity, participant.name || participant.identity);
    });
    room.on(LK.RoomEvent.TrackUnsubscribed, (track) => {
      track.detach().forEach((element) => element.remove());
    });
    room.on(LK.RoomEvent.ParticipantDisconnected, (participant) => {
      $("participant-grid")
        .querySelector('[data-identity="' + CSS.escape(participant.identity) + '"]')
        ?.remove();
    });
    room.on(LK.RoomEvent.Disconnected, () => {
      $("connection-state").textContent = "DISCONNECTED";
    });

    await room.connect(data.server_url, data.participant_token);
    await room.localParticipant.enableCameraAndMicrophone();

    for (const publication of room.localParticipant.videoTrackPublications.values()) {
      if (publication.track) attach(publication.track, "you", name);
    }

    $("console-room").textContent = roomName;
    $("console").hidden = false;
    $("setup").hidden = true;
    $("connection-state").textContent = "CONNECTED";
    ["toggle-mic", "toggle-camera", "share-screen", "leave-room"].forEach((id) => {
      $(id).disabled = false;
    });
    if (role === "host") $("start-recording").disabled = false;
  } catch (error) {
    status(error.message || "Could not join the room.");
    $("join-room").disabled = false;
  }
}

async function startRecording() {
  if (role !== "host" || !room) return;
  if (!$("record-consent").checked) {
    $("recording-status").textContent = "Confirm that every participant has consented before recording.";
    return;
  }

  const endpoint = $("api-endpoint").value.trim().replace(/\/api\/token\/?$/, "/api/recording/start");
  $("start-recording").disabled = true;

  try {
    const response = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Studio-Key": $("studio-key").value },
      body: JSON.stringify({ room_name: $("room-name").value.trim(), consent_confirmed: true })
    });
    const data = await response.json();
    if (!response.ok) throw Error(data.error || "Recording could not start.");

    egressId = data.egress_id;
    $("recording-status").textContent = "Recording is starting · " + egressId;
    $("stop-recording").disabled = false;
    $("connection-state").textContent = "RECORDING";
  } catch (error) {
    $("recording-status").textContent = error.message;
    $("start-recording").disabled = false;
  }
}

async function stopRecording() {
  if (!egressId) return;
  $("stop-recording").disabled = true;

  try {
    const endpoint = $("api-endpoint").value.trim().replace(/\/api\/token\/?$/, "/api/recording/stop");
    const response = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Studio-Key": $("studio-key").value },
      body: JSON.stringify({ egress_id: egressId })
    });
    const data = await response.json();
    if (!response.ok) throw Error(data.error || "Recording could not stop.");

    $("recording-status").textContent = "Recording stop requested. Check object storage for the completed MP4 and HLS files.";
    $("connection-state").textContent = "CONNECTED";
    egressId = null;
    $("start-recording").disabled = false;
  } catch (error) {
    $("recording-status").textContent = error.message;
    $("stop-recording").disabled = false;
  }
}

$("start-recording").addEventListener("click", startRecording);
$("stop-recording").addEventListener("click", stopRecording);
$("join-room").addEventListener("click", join);

$("toggle-mic").addEventListener("click", async () => {
  if (!room) return;
  const enabled = room.localParticipant.isMicrophoneEnabled;
  await room.localParticipant.setMicrophoneEnabled(!enabled);
  $("toggle-mic").textContent = enabled ? "Unmute microphone" : "Mute microphone";
});

$("toggle-camera").addEventListener("click", async () => {
  if (!room) return;
  const enabled = room.localParticipant.isCameraEnabled;
  await room.localParticipant.setCameraEnabled(!enabled);
  $("toggle-camera").textContent = enabled ? "Turn camera on" : "Turn camera off";
});

$("share-screen").addEventListener("click", async () => {
  if (!room) return;
  try {
    const enabled = room.localParticipant.isScreenShareEnabled;
    await room.localParticipant.setScreenShareEnabled(!enabled);
    $("share-screen").textContent = enabled ? "Share screen" : "Stop sharing";
  } catch (error) {
    status(error.message || "Screen sharing failed.");
  }
});

$("leave-room").addEventListener("click", async () => {
  if (egressId) await stopRecording();
  if (room) await room.disconnect();
  room = null;
  $("console").hidden = true;
  $("setup").hidden = false;
  $("join-room").disabled = false;
  status("You have left the studio.");
});


$("publish-episode").addEventListener("click", async () => {
  const endpoint = $("api-endpoint").value.trim().replace(/\/api\/token\/?$/, "/api/episodes/publish");
  const title = $("publish-title").value.trim();
  const videoUrl = $("publish-video-url").value.trim();
  if (!endpoint || !title || !videoUrl) {
    $("publish-status").textContent = "Enter the API endpoint, episode title and public MP4 URL.";
    return;
  }
  if (!$("studio-key").value) {
    $("publish-status").textContent = "The host access key is required.";
    return;
  }
  $("publish-episode").disabled = true;
  $("publish-status").textContent = "Publishing the episode to the QudiTalk archive…";
  try {
    const response = await fetch(endpoint, {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Studio-Key": $("studio-key").value },
      body: JSON.stringify({
        title,
        video_url: videoUrl,
        guest: $("publish-guest").value.trim(),
        date: $("publish-date").value,
        detail: $("publish-detail").value.trim(),
        poster: $("publish-poster").value.trim() || null,
        feature: $("publish-feature").checked
      })
    });
    const data = await response.json();
    if (!response.ok) throw Error(data.error || "Episode publication failed.");
    $("publish-status").textContent = "Published. The archive will refresh automatically. " + (data.commit_url || "");
    $("publish-title").value = "";
    $("publish-video-url").value = "";
    $("publish-guest").value = "";
    $("publish-detail").value = "";
    $("publish-poster").value = "";
    $("publish-feature").checked = false;
  } catch (error) {
    $("publish-status").textContent = error.message || "Episode publication failed.";
  } finally {
    $("publish-episode").disabled = false;
  }
});
