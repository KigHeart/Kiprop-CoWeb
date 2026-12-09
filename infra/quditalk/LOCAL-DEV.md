# QudiTalk local development

This stack is for local integration testing only. It uses development credentials and must not be exposed to the public internet.

## Requirements

- Windows 10/11 with Docker Desktop running (Linux containers).
- Python 3 for serving the static site.
- A browser with camera/microphone permissions.

## Start

From the repository root in PowerShell:

```powershell
.\scripts\quditalk-dev.ps1
```

The first run creates an ignored `.env.local` from `.env.local.example` and builds/starts Redis, LiveKit, LiveKit Egress, MinIO and the Rust API.

In a second PowerShell window, from the repository root:

```powershell
py -m http.server 4173
```

Open `http://localhost:4173/quditalk/studio/`. In the Studio API endpoint field enter `http://localhost:8080/api/token`; use the local studio key from `.env.local`. Create a room and join as host. Use **Copy guest invitation** and open it in a second browser profile or another device on the same network (for another device, change the site/API host binding and allowed origin first; this default is loopback-only).

- API health: `http://localhost:8080/health`
- LiveKit WebSocket: `ws://localhost:7880`
- MinIO console: `http://localhost:9001` (credentials in compose file; local only)
- Media bucket: `quditalk-media`

## Stop and inspect

```powershell
docker compose --env-file .env.local -f quditalk-dev.compose.yml ps
docker compose --env-file .env.local -f quditalk-dev.compose.yml logs -f api livekit egress
docker compose --env-file .env.local -f quditalk-dev.compose.yml down
```

Use `down -v` only when you intentionally want to delete local Redis and media data.

## Recording notes

The API starts a composite MP4 plus HLS segment output. Egress writes to the local MinIO S3-compatible bucket. After stopping a recording, inspect the bucket in MinIO. A successful API response means the request was accepted; it does not prove that the media files finished uploading or play correctly.

The browser receives `LIVEKIT_URL` (localhost), while the API and Egress use the internal Docker service address. That distinction is why `LIVEKIT_API_URL` is separate.

## Known limits

- Local development credentials are public in this repository; never reuse them in production.
- This compose file is not a hardened public deployment.
- The static site remains served by Python; it is not bundled into the API container.
- A second physical device needs LAN binding, firewall rules, a reachable host address, and a matching CORS origin. Do not expose this stack to the internet.
- Before launch, test the MP4 and HLS outputs, browser playback, reconnects, guest invitation expiry, and recording consent in real browsers.
