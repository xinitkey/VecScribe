#!/bin/sh
# Optional, after install.sh. Never publishes a route or changes the receiver.
set -eu
here=$(dirname "$(readlink -f "$0")")
[ "$(id -u)" = 0 ] || { echo "Нужен sudo: sudo sh $0" >&2; exit 1; }
[ "$(systemctl --version | awk 'NR==1 {print $2}')" -ge 257 ] || { echo "Нужен systemd 257 или новее" >&2; exit 1; }
systemctl is-active --quiet vecscribe-stats || { echo "Сначала запустите vecscribe-stats" >&2; exit 1; }
test -f /opt/vecscribe-stats/vecscribe_stats.py
test -f /var/lib/vecscribe-stats/stats.sqlite3
test -s /etc/vecscribe-dashboard.json || { echo "Заполните /etc/vecscribe-dashboard.json" >&2; exit 1; }
chown root:root /etc/vecscribe-dashboard.json
chmod 600 /etc/vecscribe-dashboard.json
/usr/bin/python3 -I -B -c 'from jwt import PyJWKClient, decode; from jwt.algorithms import RSAAlgorithm'
install -m 644 "$here/dashboard.py" /opt/vecscribe-stats/dashboard.py
install -m 644 "$here/vecscribe-dashboard.service" /etc/systemd/system/vecscribe-dashboard.service
systemctl daemon-reload
systemctl enable --quiet vecscribe-dashboard
systemctl restart vecscribe-dashboard
for _ in 1 2 3 4 5 6 7 8 9 10; do
    answer=$(curl --noproxy '*' -s -o /dev/null -w '%{http_code}' --max-time 3 http://127.0.0.1:8788/ || true)
    if [ "$answer" = 403 ] && systemctl is-active --quiet vecscribe-dashboard; then
        echo "Готово. Страница на 127.0.0.1:8788 отклоняет запрос без Cloudflare Access."
        exit 0
    fi
    sleep 1
done
systemctl stop vecscribe-dashboard
echo "Страница остановлена. Проверьте journalctl -u vecscribe-dashboard -n 20" >&2
exit 1
