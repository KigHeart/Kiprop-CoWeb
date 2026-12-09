# QudiTalk broadcast platform

QudiTalk is the τQDhub video and live-conversation platform. The public Watch page is hosted with the static site. Your unlinked private production entry at `/quditalk/host/` connects to a separately hosted LiveKit media server through a token API. The host key is required for privileged API operations; the static HTML route itself is not an authentication boundary.

## Included now
- Public 16:9 broadcast player and live indicator driven by media.json.
- Episode archive driven by a simple JSON catalogue.
- Private browser studio with host/guest room joining, camera, microphone, remote participant video and screen sharing.
- In-browser graphics desk for guest lower-thirds, episode title cards and topic cards, with transparent-free PNG export.
- Guest invitation links scoped to a room name.
- No fabricated live stream, guest or episode is shown when media is not configured.

## Live media server required
GitHub Pages cannot host a WebRTC media server or sign LiveKit access tokens. Deploy LiveKit and a token service on infrastructure you control. The browser Studio expects a POST token endpoint returning:
```json
{ "server_url": "wss://media.example.org", "participant_token": "SIGNED_LIVEKIT_JWT" }
```
Request body: `{ "room_name": "quditalk-episode-01", "participant_name": "Host", "role": "host" }`.

The endpoint must validate `X-Studio-Key` for host requests. Guest requests use `role: "guest"`; do not grant guests room administration. Tokens must be short-lived, scoped to the requested room, and grant only necessary publish/subscribe permissions. Restrict CORS to the τQDhub origin and use HTTPS/WSS.

Server-only secrets: `LIVEKIT_URL`, `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET`, and `QUDITALK_STUDIO_KEY`. Never commit them or put them in browser JavaScript.

## Live broadcast, recording and archive
Enable LiveKit Egress on the media deployment for room recording and live HLS/RTMP output. Configure recording files to go to object storage you control. The Watch page accepts an HLS URL; episodes can use MP4 URLs. Edit media.json to publish:
```json
{
  "live": { "hls_url": "https://media.example.org/live/quditalk/index.m3u8", "title": "QudiTalk Live", "detail": "Live conversation" },
  "featured": null,
  "episodes": [
    { "title": "Episode title", "guest": "Guest name", "date": "2027-01-05", "video_url": "https://media.example.org/episodes/episode-01.mp4", "poster": "https://media.example.org/episodes/episode-01.jpg" }
  ]
}
```
Use HTTPS media hosting with CORS enabled for the τQDhub domain. Native HLS playback is supported where the browser provides it; MP4 is broadly supported.

## Local preview
Run `python3 -m http.server 8000` from the repository root and open `http://localhost:8000/quditalk/`. Studio requires the separately running token endpoint and LiveKit deployment. Camera and microphone access require HTTPS or localhost.

## Production safeguards
- Authenticate host token requests; issue guest tokens only for explicit invitations.
- Use random, unguessable room names, short token expiry, participant limits and rate limits.
- Obtain explicit recording consent from every participant and visibly indicate when recording is active.
- Keep master recordings in object storage; publish reviewed episodes to the public archive.
- Add authenticated Egress start/stop controls and a producer workflow before treating recording as production-ready.

## Backend implementation

The Rust/Axum service lives at `services/quditalk-api/`. See its README and DEPLOYMENT.md for the API contract, LiveKit/Egress setup, secret configuration, and production checklist. It must be deployed separately from GitHub Pages.
