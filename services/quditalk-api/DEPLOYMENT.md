# QudiTalk live infrastructure deployment

This repository contains the website, browser studio, graphics desk and token/recording API. The realtime media plane is a separate service: GitHub Pages cannot run WebRTC SFU, TURN or Egress workers.

## Recommended first production topology

- **LiveKit server**: WebRTC SFU, public WSS endpoint, UDP media range and TURN/TLS.
- **LiveKit Egress**: separate worker with access to the same Redis instance and API credentials; allocate at least 4 vCPU and 4 GB RAM for composite room recording.
- **QudiTalk API**: this Rust service, reachable over HTTPS.
- **Object storage**: S3-compatible bucket for MP4 masters and HLS segments.
- **Public playback**: HTTPS CDN or object-storage origin with CORS configured for `https://kigheart.github.io`.
- **Static site**: remains on GitHub Pages.

LiveKit's official VM deployment generator produces the domain-specific LiveKit, Redis, Caddy and optional Egress deployment files. Start from the official generator rather than using an untested generic compose file:

```sh
docker pull livekit/generate
docker run --rm -it -v "$PWD:/output" livekit/generate
```

Follow the generated deployment's instructions for DNS, TLS, firewall ports and Egress. LiveKit's production deployment recommends Redis, public IP discovery, TCP fallback, a UDP port range and TURN/TLS. The Egress worker must use the same Redis as LiveKit and the matching API key/secret.

Official guides:
- https://docs.livekit.io/transport/self-hosting/vm/
- https://docs.livekit.io/transport/self-hosting/egress/
- https://docs.livekit.io/reference/other/egress/api/

## Deploy the QudiTalk API

Build the image from this directory:

```sh
docker build -t quditalk-api .
```

Run it behind an HTTPS reverse proxy. Set the variables from `.env.example` in the host's secret manager or container environment. Do not commit real values. The API needs network access to the LiveKit HTTPS/Twirp endpoint; the browser needs the LiveKit WSS endpoint.

The API token endpoint URL entered in Studio must end with `/api/token`, for example `https://api.example.org/api/token`. Set `QUDITALK_ALLOWED_ORIGIN=https://kigheart.github.io` to the exact website origin. If the site is moved to a custom domain, update this value.

## Guest invitation flow

The host enters the API endpoint and host key in Studio, then chooses **Copy guest invitation**. The API signs a room-bound invite that expires after 24 hours. The guest opens that link and joins without receiving the host key. Do not manually share room tokens or API secrets.

## Recording and publishing

1. Host and guest join the room.
2. Host confirms all participants have consented.
3. Host starts recording. The API requests one composite MP4 and one rolling HLS output from LiveKit Egress.
4. Host stops recording. Wait for Egress completion and confirm the MP4 and playlist/segments exist in object storage.
5. Publish the reviewed MP4 URL in `quditalk/media.json` under `episodes`. Set `live.hls_url` only when the HLS playlist is reachable and tested from a browser outside the server network.
6. Keep the archive master private until the episode is approved for publication.

## Go-live checklist

- [ ] Domain DNS and TLS are valid for LiveKit and API endpoints.
- [ ] LiveKit server is reachable over WSS and the configured UDP/TCP media ports.
- [ ] Egress worker is healthy and connected to the same Redis instance.
- [ ] S3 credentials are write-scoped to the QudiTalk media bucket/prefix.
- [ ] API health endpoint returns `ok`.
- [ ] Host can create a guest invitation; an unrelated/expired invitation is rejected.
- [ ] Host and guest can join from separate networks and exchange audio/video.
- [ ] Consent checkbox is required before recording.
- [ ] MP4 and HLS outputs are confirmed in storage after stopping a test recording.
- [ ] HLS playback works in Chrome/Firefox via hls.js and Safari native HLS.
- [ ] Public episode is only added to the manifest after review.

## Publish episodes from Studio

The host-only **Publish a conversation** panel writes the reviewed episode into `quditalk/media.json` through the GitHub Contents API. Configure these variables on the API service:

- `QUDITALK_PUBLISH_GITHUB_TOKEN`: fine-grained GitHub token scoped to this repository with **Contents: Read and write**. Store it as a server secret; never place it in browser code or commit it.
- `QUDITALK_PUBLISH_REPOSITORY=KigHeart/Kiprop-CoWeb`
- `QUDITALK_PUBLISH_BRANCH=main`

The host enters the public HTTPS MP4 URL and episode metadata in Studio. The API checks the host key, validates the metadata, rejects duplicate video URLs, and commits the manifest update. If the token is absent, publishing remains disabled by the API with a clear configuration error. The MP4 and poster must already be hosted at public HTTPS URLs; this endpoint publishes metadata, not video uploads.
