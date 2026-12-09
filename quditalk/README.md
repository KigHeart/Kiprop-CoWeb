# QudiTalk

QudiTalk is Kiprop Yego's private meeting, broadcasting and podcast-production environment, with a separate public watch page and episode archive.

## Product surfaces

- Public: `/quditalk/` — watch the broadcast and published episodes. No meeting creation or production controls appear in public navigation.
- Private production entry: `/quditalk/host/` — unlinked from the public site. The host enters the API URL and private host key to start a room.
- Guests: join through a room-bound, signed invitation link issued by the host.

The static host entry page is not itself an authentication boundary. Privileged operations are gated by the Rust API's host key. For production deployment, put the host route behind an additional identity-aware access gateway (or equivalent server-side authentication) and keep the API host key private.

## Implemented in the browser client

- LiveKit room join for host and invited guests.
- Local camera and microphone; remote audio/video tracks.
- Screen sharing and participant tiles.
- Room-bound guest invitation links with 24-hour expiry.
- Consent-confirmed recording start/stop through LiveKit Egress.
- Episode publication to the public `media.json` catalogue through the API.

## Infrastructure required

GitHub Pages serves only static files. It does not run WebRTC media, sign tokens, record sessions or store media. Deploy the Rust/Axum API, LiveKit server, LiveKit Egress and S3-compatible media storage on infrastructure you control. Configure HTTPS/WSS and restrict CORS to the exact site origin.

Required server secrets:
- `LIVEKIT_URL`
- `LIVEKIT_API_KEY`
- `LIVEKIT_API_SECRET`
- `QUDITALK_STUDIO_KEY`
- `QUDITALK_INVITE_SECRET`

For recording, configure `RECORDING_S3_BUCKET`, `RECORDING_S3_ACCESS_KEY`, `RECORDING_S3_SECRET`, `RECORDING_S3_REGION` and, where applicable, `RECORDING_S3_ENDPOINT`.

For episode publishing, configure `QUDITALK_PUBLISH_GITHUB_TOKEN`, `QUDITALK_PUBLISH_REPOSITORY=KigHeart/Kiprop-CoWeb` and `QUDITALK_PUBLISH_BRANCH=main`. Use a narrowly scoped GitHub token with contents-write access to this repository only. Never put it in browser code.

## Broadcast and publishing workflow

The host joins the room, invites guests, obtains recording consent and starts Egress. Egress produces the programme outputs in configured object storage. After reviewing the finished master and confirming the public media URL, the host publishes the episode from the private production page. The public archive reads `quditalk/media.json`.

The current client includes room, guest invitation, recording and episode-publishing controls. A production broadcast still depends on a correctly configured LiveKit Egress deployment, public HLS playlist URL and media storage/CDN. The current recording-start action does not automatically register a live HLS URL in the public manifest; that broadcast handoff remains to be completed.

## CI and preview

Run `python3 -m http.server 8000` from the repository root and open `http://localhost:8000/quditalk/`. The private production page is at `http://localhost:8000/quditalk/host/`. Camera and microphone access require HTTPS or localhost.

## Production safeguards

- Add server-side identity-aware protection to the private host route.
- Keep the host key and all media/GitHub secrets server-side.
- Enforce room-specific, short-lived participant tokens and least-privilege permissions.
- Use rate limits, participant limits and unguessable room identifiers.
- Obtain and visibly indicate recording consent for every participant.
- Verify Egress completion and media availability before publishing.
