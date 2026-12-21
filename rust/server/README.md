# Сервер статистики VecScribe

Принимает добровольную статистику программы и складывает её в общие счётчики по дням. Сами отчёты, IP-адреса и заголовки не хранит и в журнал не пишет. Счётчики старше года удаляет сам. Самому приёмнику нужен только Python 3.9 или новее.

## Что здесь

- `vecscribe_stats.py`: сервер и показ счётчиков;
- `vecscribe-stats.service`: автозапуск, отдельный пользователь без прав, сеть только внутри компьютера;
- `install.sh`: установка и обновление, нужен sudo;
- `test_vecscribe_stats.py`: тесты приёмника, `python3 -m unittest test_vecscribe_stats` в этой папке.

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

## Закрытая страница для владельца

Публичный приёмник на порту 8787 остаётся как есть. Для просмотра есть отдельная служба на 127.0.0.1:8788.
Она видит базу только для чтения, проверяет подпись и срок действия [токена Cloudflare Access](https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/validating-json/),
его издателя, приложение и адрес владельца. Страница работает без JavaScript, не запрашивает сторонние ресурсы и не ведёт журнал запросов.
Количество программ считается отдельно за каждый месяц. Если одна программа работала два дня, это два дня работы.

1. В Cloudflare Zero Trust включите вход по коду на почту. В Access создайте приложение Self-hosted на отдельном имени, например
   `stats.xinitkey.xyz`, для всех путей. Добавьте одно правило Allow → Include → Emails с вашим точным адресом.
   Отключите остальные способы входа для этого приложения, не добавляйте Bypass. Выберите короткий срок сессии.
   Не меняйте правила для `vecscribe-stats.xinitkey.xyz`, иначе перестанут приходить отчёты.
2. На сервере нужны systemd 257 или новее (для [режима ro](https://man7.org/linux/man-pages/man5/systemd.exec.5.html)),
   Python с PyJWT и cryptography. На Ubuntu 26.04 установите их через `sudo apt install python3-jwt python3-cryptography`.
   Сначала должен работать приёмник. Для новой установки запустите `sudo sh install.sh`.
3. Создайте вне репозитория файл `/etc/vecscribe-dashboard.json` с правами 600, владелец root.
   Впишите имя команды без .cloudflareaccess.com, Application Audience (AUD) из настроек приложения и адрес из правила Allow.

       {"team":"TEAM","audience":"AUD","email":"EMAIL"}

4. В этой папке выполните `sudo sh install-dashboard.sh`. Установщик проверяет, что запрос без токена получает 403.
   Для получения открытых ключей службе нужны DNS и HTTPS к домену вашей команды. Обновление ключей может занять до пяти минут.
5. После настройки Access добавьте в тот же туннель маршрут для нового имени на `http://127.0.0.1:8788`.
   Отключите кэширование для него. Откройте в приватном окне адрес нового сайта. До входа должна появиться страница Access.
   Войдите по коду и выберите нужный месяц. Если нет приглашения войти, отключите маршрут и проверьте имя и правила приложения.

Для обновления страницы повторите шаг 4. После изменения настроек перезапустите службу.
Чтобы отключить просмотр, уберите маршрут и выполните `sudo systemctl disable --now vecscribe-dashboard`.
Приём отчётов продолжится. При удалении всего сервера сначала отключите просмотр.

Тесты страницы используют одноразовый ключ и локальную временную базу.
В виртуальном окружении выполните `python -m pip install -r requirements-dashboard.txt`, затем `python -m unittest`.
Без зависимостей страницы можно отдельно проверить приёмник через `python -m unittest test_vecscribe_stats`.

## Удалить

Сначала закрытую страницу, если она стояла (маршрут уберите в Cloudflare):

    sudo systemctl disable --now vecscribe-dashboard
    sudo rm /etc/systemd/system/vecscribe-dashboard.service /etc/vecscribe-dashboard.json

Затем приёмник вместе со счётчиками:

    sudo systemctl disable --now vecscribe-stats
    sudo rm -r /opt/vecscribe-stats /etc/systemd/system/vecscribe-stats.service /usr/local/bin/vecscribe-stats
    sudo rm -r /var/lib/private/vecscribe-stats /var/lib/vecscribe-stats
