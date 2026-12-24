#!/bin/sh
for ep; do :; done
check=$(cat "$0.check" 2>/dev/null || echo failure)
pull="{\"number\":23,\"state\":\"open\",\"draft\":false,\"html_url\":\"https://github.com/acme/widgets/pull/23\",\"head\":{\"ref\":\"work\",\"sha\":\"$(git rev-parse HEAD)\"},\"base\":{\"ref\":\"main\",\"sha\":\"0\"},\"auto_merge\":null,\"mergeable\":true}"
case "$ep" in
*"/pulls?"*) body="[$pull]" ;;
*/pulls/*) body="$pull" ;;
*/check-runs*) body='{"check_runs":[{"id":1,"name":"check","status":"completed","conclusion":"'"$check"'"},{"id":2,"name":"rules","status":"completed","conclusion":"success"}]}' ;;
*/status) body='{"statuses":[]}' ;;
*/rules/branches/*) body='[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"check"},{"context":"rules"}]}}]' ;;
esac
printf 'HTTP/2.0 200 OK\n\n%s' "$body"
