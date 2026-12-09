# QudiTalk API service

Rust/Axum token issuer for the τQDhub QudiTalk Studio. It never exposes the LiveKit API secret to the browser.

## Run
1. Install a LiveKit server and configure its public WSS URL, API key and API secret.
2. Copy `.env.example` to `.env`, generate two independent random secrets for `QUDITALK_STUDIO_KEY` and `QUDITALK_INVITE_SECRET`, and fill the values.
3. Export the environment variables and run `cargo run --release`.
4. Expose this service behind HTTPS. Configure CORS to the exact τQDhub origin.

## Routes
- `GET /health`: liveness check.
- `POST /api/invite`: host-only; requires `X-Studio-Key`; body `{"room_name":"quditalk-episode-01"}`; returns a signed, 24-hour guest invite.
- `POST /api/token`: body `{"room_name":"...","participant_name":"...","role":"host|guest","invite_token":"..."}`. Host requests require `X-Studio-Key`; guest requests require the signed room-specific invitation. Returns `server_url` and a ten-minute participant token.

Room names are restricted to 64 ASCII letters, digits, hyphens and underscores. Participant identities are random UUIDs. Tokens are room-scoped and grant publish/subscribe but not room administration.

## Important
This service issues room-join tokens; it does not itself run the LiveKit media server, Egress, recording storage, HLS distribution or episode publishing. Deploy and configure those services separately. Do not put secrets in the static site or commit a real `.env`.
