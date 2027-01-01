Following instruction might not be complete.

```
mkdir -p backend/db backend/data/firmware
```

Put firmware in `backend/data/firmware`. Add reference to firmware
files with `create_firmware.py` script.

```
mkdir -p proxy/html/controller
```

Put controller release files, packed with `pack.sh`, into the above folder.

Create backend/config.yaml (see example_config.yaml). Set pepper to a quality random value
e.g. `openssl rand -base64 32`.

```
adduser --system --group spotiled
chown -R spotiled:spotiled backend/db
```

Set env variables needed by docker-compose. Create .env file and put APP_UID, APP_GID
and DOMAIN keys there. set APP_UID and APP_GID according to `id spotiled` output.
Set DOMAIN to e.g. `domena.pl`.

Start the server. You might have to login to dockerhub to pull the images.
```
touch token.txt
chmod 600 token.txt
vi token.txt    # paste the personal access token
cat token.txt | docker login --password-stdin
docker compose up --build
```

Add a cron job that will update the nginx tls certs.
```
(crontab -l 2>/dev/null; echo "17 3,15 * * * /path/to/renew-certs.sh") | crontab -
```
