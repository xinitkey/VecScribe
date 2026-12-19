# Сервер статистики VecScribe

Принимает добровольную статистику программы и складывает её в общие счётчики по дням. Сами отчёты, IP-адреса и заголовки не хранит и в журнал не пишет. Счётчики старше года удаляет сам. Нужен только Python 3.9 или новее.

## Что здесь

- `vecscribe_stats.py`: сервер и показ счётчиков;
- `vecscribe-stats.service`: автозапуск, отдельный пользователь без прав, сеть только внутри компьютера;
- `install.sh`: установка и обновление, нужен sudo;
- `test_vecscribe_stats.py`: тесты, `python3 -m unittest` в этой папке.

## Установка

1. Скопировать папку на сервер и выполнить `sudo sh install.sh`. Сервер начнёт слушать `127.0.0.1:8787`, снаружи он не виден.
2. Дать ему адрес с HTTPS. С туннелем Cloudflare: Networking → Tunnels → нужный туннель → вкладка Routes → Add route → Published application, поддомен `vecscribe-stats`, домен `xinitkey.xyz`, в Service URL вписать `http://localhost:8787`. Cloudflare Access на это имя не ставить: программа войти не сможет.
3. Проверить снаружи. Ответ `400` значит, что всё работает: пустой отчёт отвергнут и не посчитан.

       curl -s -o /dev/null -w '%{http_code}\n' -H 'User-Agent: VecScribe' -d '{}' https://vecscribe-stats.xinitkey.xyz/v1

   Ответ `403` значит, что запрос остановила Cloudflare. Browser Integrity Check можно отключить для одного имени правилом (Configuration Rule). Bot Fight Mode отключается только для всего домена: Security → Settings → Bot traffic.
4. Вписать адрес и имя ответственного в `packaging/stats.json` и собрать пакет, см. `packaging/legal/README.md`.

Адрес попадает в каждую выпущенную программу, и сменить его у тех, кто не обновился, нельзя. Выбран `https://vecscribe-stats.xinitkey.xyz/v1`. Домен должен быть в том же аккаунте Cloudflare, что и туннель. Включите автопродление: если домен освободится, отчёты старых программ будет получать тот, кто его купит. Личный сайт на `xinitkey.xyz` этому не мешает, но Bot Fight Mode на домене не включайте: он действует и на поддомены и может не пустить программу. Если сервер выключен, отчёты не теряются: программа пришлёт их при следующем запуске.

Не ставьте перед сервером nginx с обычным журналом: он записывает IP-адреса, а политика обещает обратное.

## Посмотреть, что пришло

    sudo vecscribe-stats
    sudo vecscribe-stats --json

«Программ» — сколько программ открывали в этом месяце, «дней с программой» — сколько раз в день её открывал хоть кто-то, по одному разу на программу. Подделать отчёт может любой, кто знает адрес, поэтому числа приблизительные.

Обнулить счётчики, например перед выпуском, чтобы убрать пробные отчёты:

    sudo systemctl stop vecscribe-stats
    sudo rm /var/lib/vecscribe-stats/stats.sqlite3
    sudo systemctl start vecscribe-stats

## Удалить

    sudo systemctl disable --now vecscribe-stats
    sudo rm -r /opt/vecscribe-stats /etc/systemd/system/vecscribe-stats.service /usr/local/bin/vecscribe-stats
    sudo rm -r /var/lib/private/vecscribe-stats /var/lib/vecscribe-stats
