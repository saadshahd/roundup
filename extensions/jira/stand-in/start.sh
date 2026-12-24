#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
trap 'exit 130' INT TERM
cd "$folder"
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=Jira stand-in" \
	-addext "subjectAltName=DNS:localhost" -keyout key.pem -out cert.pem 2>openssl.log || { cat openssl.log >&2; exit 1; }
node --input-type=module --eval 'const { environment } = await import(process.argv[1]); process.stdout.write(JSON.stringify(environment));' "$here/environment.ts" >jira.json
cat <<EOF
Jira stand-in: https://localhost:8443
Start the App from a shell with this variable, so that its Extensions trust the stand-in:
  NODE_EXTRA_CA_CERTS=$folder/cert.pem
Settings, jira: site localhost:8443, email mo@stand-in.test, project key SHOP, API token stand-in-token
Every start begins with the same tickets. Control-C stops it.
EOF
npm exec --yes --package=@mockoon/cli@9.12.0 -- mockoon-cli start --data jira.json --disable-admin-api
