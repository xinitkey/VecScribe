#!/bin/sh
# Puts the counting server in its place and starts it; run again after a change of the files. With sudo.
set -eu
here=$(dirname "$(readlink -f "$0")")
[ "$(id -u)" = 0 ] || { echo "Нужен sudo: sudo sh $0" >&2; exit 1; }

install -d -m 755 /opt/vecscribe-stats
install -m 644 "$here/vecscribe_stats.py" /opt/vecscribe-stats/vecscribe_stats.py
install -m 644 "$here/vecscribe-stats.service" /etc/systemd/system/vecscribe-stats.service
cat > /usr/local/bin/vecscribe-stats <<'END'
#!/bin/sh
exec /usr/bin/python3 -I -B /opt/vecscribe-stats/vecscribe_stats.py show --data /var/lib/vecscribe-stats/stats.sqlite3 "$@"
END
chmod 755 /usr/local/bin/vecscribe-stats
systemctl daemon-reload
systemctl enable --quiet vecscribe-stats
systemctl restart vecscribe-stats

# something that is no report is turned away with 400: the server listens, and nothing is counted
answer=000
for _ in 1 2 3 4 5 6 7 8 9 10; do
    answer=$(curl --silent --output /dev/null --write-out '%{http_code}' --max-time 3 --data '{}' http://127.0.0.1:8787/v1 || true)
    [ "$answer" = 400 ] && break
    sleep 1
done
if [ "$answer" = 400 ] && [ -f /var/lib/vecscribe-stats/stats.sqlite3 ]; then
    echo "Готово: сервер статистики работает на 127.0.0.1:8787"
else
    echo "Сервер не отвечает (код $answer). Что он говорит:" >&2
    journalctl --unit vecscribe-stats --lines 20 --no-pager >&2
    exit 1
fi
