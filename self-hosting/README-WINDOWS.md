# RustyDivingClub self-hosting on a Windows mini-PC

This deployment runs the existing Rust/Axum application and PostgreSQL in Docker Desktop. Caddy protects the application with HTTP Basic Authentication. Cloudflare Tunnel provides an outbound-only connection from the mini-PC, so a public/static IP and router port-forwarding are not required.

## Important architecture note: GitHub Pages subdirectory

GitHub Pages remains the host for the al-folio site. To make `https://YOURDOMAIN/rusty-diving-club/` reach this mini-PC while all other paths remain on GitHub Pages, use Cloudflare DNS and a Cloudflare Worker route. The Worker forwards only `/rusty-diving-club/*` to a separate Tunnel hostname. The Worker file is in `cloudflare-worker/worker.js`.

This setup assumes the domain is on Cloudflare DNS (or otherwise has Cloudflare proxy/Worker routing configured). If you cannot use Cloudflare, the dependable alternative is a subdomain such as `club.YOURDOMAIN` pointing to the Tunnel.

## 1. Install Windows prerequisites

1. Use a supported 64-bit Windows 10/11 mini-PC with virtualization enabled.
2. Install Docker Desktop: https://www.docker.com/products/docker-desktop/
3. During setup, use the WSL 2 backend. Start Docker Desktop and wait until its engine is running.
4. In Docker Desktop, enable **Start Docker Desktop when you sign in**.
5. Prevent the mini-PC from sleeping while plugged in. It must remain powered on and connected to the internet for remote access.
6. Install Git for Windows if you will clone/pull the project: https://git-scm.com/download/win

## 2. Prepare secrets

Open PowerShell in this `self-hosting` directory and run:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\scripts\setup-windows.ps1
```

Choose a unique username and a strong password (at least 14 characters). The script creates `self-hosting/.env`, generates a Caddy password hash and a random database password. Never share or commit `.env`.

## 3. Start the containers

From this directory:

```powershell
docker compose up --build -d
docker compose ps
docker compose logs -f app
```

The app is reachable locally through Caddy at:

`http://localhost:8081/rusty-diving-club/`

A browser login prompt should appear. Use the username/password chosen in step 2. The application container and database are not published directly to the LAN or internet. PostgreSQL data is kept in the named Docker volume `postgres_data`.

## 4. Set up Cloudflare Tunnel

1. Add your domain to Cloudflare and activate Cloudflare's nameservers at your registrar if it is not already using Cloudflare DNS.
2. In the Cloudflare dashboard, open **Zero Trust → Networks → Tunnels** and create a remotely-managed tunnel.
3. Add a public hostname such as `club-origin.YOURDOMAIN` and set its service to `http://caddy:80` if using a tunnel container in the same Docker network. For a remotely-managed token tunnel, this service target is resolved by the connector; if the dashboard's connector cannot resolve the Docker service name, use the local cloudflared configuration method in Cloudflare's dashboard or run cloudflared as a host process and target `http://host.docker.internal:8081`.
4. Copy the tunnel token. Put it in `CF_TUNNEL_TOKEN=` in `self-hosting/.env`. Keep the token secret.
5. Start the tunnel connector:

```powershell
docker compose --profile tunnel up -d cloudflared
docker compose logs -f cloudflared
```

The tunnel's public hostname must point to the Caddy service, not directly to the Rust app, so the password check cannot be bypassed.

## 5. Route only the application subdirectory to the tunnel

1. In Cloudflare Workers & Pages, create a Worker and paste `cloudflare-worker/worker.js`.
2. Change `ORIGIN_HOST` in that file to the tunnel hostname created above, e.g. `club-origin.YOURDOMAIN`.
3. Deploy the Worker and add the route `YOURDOMAIN/rusty-diving-club/*` for the zone.
4. Add both Worker routes: `YOURDOMAIN/rusty-diving-club` and `YOURDOMAIN/rusty-diving-club/*`. Ensure the zone's DNS/proxy and Worker routes are active. Requests to other paths on the main domain should continue to GitHub Pages; only this path is intercepted by the Worker.
5. Test `https://YOURDOMAIN/rusty-diving-club/` in a private/incognito browser. The browser should prompt for credentials. Test the dashboard, creating/editing records, member spreadsheet import, loans/returns, TIV records and Excel export.

Cloudflare's exact dashboard labels may change. Do not configure a public route directly to port 8080 or to PostgreSQL.

## 6. Updating the application

After pulling a reviewed update to the source repository, run from this directory:

```powershell
docker compose up --build -d
docker image prune -f
```

Do not use `docker compose down -v`: the `-v` flag deletes the PostgreSQL data volume.

## 7. Backups and restore

Create a logical database backup:

```powershell
New-Item -ItemType Directory -Force .\backups | Out-Null
docker compose exec -T db pg_dump -U club -d rustydivingclub -Fc -f /tmp/club.dump
docker compose cp db:/tmp/club.dump .\backups\club-$(Get-Date -Format yyyyMMdd-HHmmss).dump
docker compose exec -T db rm -f /tmp/club.dump
```

Keep backups encrypted and in a second location (external disk or secure cloud storage). Test restore procedures before relying on backups. To restore into an empty database, stop the app, copy the dump into the db container and use `pg_restore`; never restore over live data without a separate backup.

## 8. Network and safety

- Cloudflare Tunnel makes an outbound connection; it normally avoids router port-forwarding and works behind CGNAT/dynamic IP.
- Do not expose ports 5432, 8080 or 8081 on the router. Compose binds the local Caddy port to loopback only.
- Keep Windows, Docker Desktop and images updated.
- Restrict physical access to the mini-PC and protect the Windows account.
- The current project has no application-level roles. Caddy Basic Auth protects the entire app with one shared credential; anyone with that credential has the same permissions.
- Database backups and exported Excel files contain club information. Store them securely.
- The app currently runs SQLx migrations on startup. The supplied initial migration is for a new database; this package must not be used to recreate an existing production database.

## Troubleshooting

```powershell
docker compose ps
docker compose logs --tail 200 app db caddy
docker compose restart app caddy
```

If Docker says WSL needs an update, run `wsl --update` in an elevated PowerShell window and restart Windows.
