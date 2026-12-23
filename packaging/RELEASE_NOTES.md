**VecScribe 1.0.0** · [English below](#english)

VecScribe пишет ваши конспекты, формулы, таблицы, фото и чертежи перьевым плоттером с платой GRBL. Программа написана
заново: теперь это обычное окно, а не страница в браузере.

### Что нового после 0.3

- Своё окно. Браузер не нужен, программа меньше.
- Для Windows есть установщик, пароль администратора не нужен. Файл без установки тоже остался.
- Рисунки, фото, чертежи и таблицы можно поставить мышью в любое место листа, текст их обойдёт.
- Плоттер засыпает, если им не пользуются: через 15 минут моторы отключаются. Время можно изменить, от 1 до 90 минут.
- Если программа закрылась или упала посреди листа, перо поднимается и моторы отпускаются.
- Второй запуск не открывает второе окно, а передаёт файл первому.
- Светлый и тёмный вид, миллиметры и дюймы на выбор.
- О проблеме можно сообщить прямо из программы. Статистика только с вашего согласия.

- Шрифт из вашего почерка: впишите буквы в тетрадный лист в клетку и сфотографируйте. Принтер не нужен, шаги с картинкой
  есть в программе.
- Более живое письмо: буквы не повторяются, строка чуть гуляет. Манера на выбор: аккуратно, живо или небрежно.
- Несколько ручек на одном листе: например, заголовки красной, формулы зелёной. Плоттер остановится и попросит
  поставить следующую.
- Поиск по всем конспектам сразу.
- Конспекты, шрифты и настройки сохраняются одним файлом, из него их можно вернуть.
- Листы сохраняются в PDF такими, какими их напишет плоттер.
- Горячие клавиши: их список открывает Ctrl+/ (на Mac Cmd+/), и любую можно поменять.
- Крупный или мелкий вид окна на выбор. Боковые панели и окно текста тянутся за край до удобного размера.

### Если у вас стоит версия 0.3

Нажмите «Обновить» в старой программе: она скачает новую и поставит её на своё место. Откроется окно, а старую вкладку
в браузере закройте, она больше не отвечает. PlotScribe (до версии 0.3.0) обновления не находит: скачайте файл сами,
калибровка перенесётся.

**Остаётся:** конспекты с прошлыми версиями, черновик, свои шрифты, калибровка и недописанный лист. Всё это лежит в
папке `.vecscribe`, новая программа читает те же файлы. Ноль, как и раньше, ставится после каждого подключения.

**Больше нет:**

- страницы в браузере, а с ней и работы с телефона или другого компьютера. Если VecScribe запущен на компьютере без
  экрана, не обновляйте его: новой программе нужен рабочий стол. Плоттер у другого компьютера подключается через
  `VecScribe-bridge`;
- обновления одной кнопкой: программа сообщит о новой версии и откроет страницу, а файл вы скачаете сами;
- вставки рисунка из буфера обмена: добавьте его кнопкой или перетащите в окно;
- установки через `pip` и файла `bridge.py`. Вместо него есть `VecScribe-bridge`, он работает без Python;
- команд в `VecScribe.exe` на Windows: для них теперь `VecScribe-cli-windows-x64.exe`.

### Какой файл взять

| Система | Файл |
|---|---|
| Windows 10 и 11 | `VecScribe-setup-windows-x64.exe`, без установки `VecScribe-windows-x64.exe` |
| Mac с процессором Apple | `VecScribe-macos-arm64.app.zip` |
| Mac с процессором Intel | `VecScribe-macos-x64.app.zip` |
| Linux на x64 (glibc 2.35 и новее) | `VecScribe-linux-x64.tar.gz` |
| Linux на ARM64 (glibc 2.35 и новее) | `VecScribe-linux-arm64.tar.gz` |

Программа не подписана платным сертификатом, поэтому при первом открытии система переспросит. **Windows:**
«Подробнее», затем «Выполнить в любом случае». **macOS:** попробуйте открыть, потом в «Системных настройках» откройте
«Конфиденциальность и безопасность» и внизу нажмите «Всё равно открыть». **Linux:** если файл не запускается,
`chmod +x VecScribe`.

### Известные ограничения

- Windows 11 с включённым «Интеллектуальным управлением приложениями» может не открыть программу без подписи совсем.
- Нужна плата с GRBL 1.1. Проверено на Grbl_ESP32 1.3a, другие платы с GRBL 1.1 проверены не все.
- На Linux кнопкам открытия файлов нужен `zenity` или `kdialog`, распознаванию текста `tesseract-ocr`.
- Если на Mac старая программа обновила себя сама, Finder продолжит показывать в свойствах прежний номер версии.
  Верный номер виден в настройках программы, а чтобы исправить и в Finder, замените программу скачанной из `.app.zip`.

---

<a id="english"></a>

VecScribe writes your notes, formulas, tables, photos and drawings with a pen plotter that has a GRBL board. The
program has been written anew: it is now an ordinary window, not a page in the browser.

### New since 0.3

- A window of its own. No browser is needed, and the program is smaller.
- An installer for Windows that needs no administrator password. The file that needs no installing is still there.
- Pictures, photos, drawings and tables can be put anywhere on the sheet with the mouse, and the text goes around them.
- The plotter falls asleep when it is not used: after 15 minutes its motors are switched off. You can choose 1 to 90
  minutes.
- If the program closes or fails in the middle of a sheet, the pen is lifted and the motors are let go.
- A second start opens no second window but hands its file to the first.
- A light and a dark look, millimetres or inches.
- A problem can be reported from the program. Statistics are sent only if you agree.

- A font from your own handwriting: write the letters on a squared notebook sheet and take a photo. No printer is needed,
  and the program shows the steps with a picture.
- Livelier writing: no letter is repeated exactly and the line wanders a little. Choose a manner: neat, natural or
  careless.
- Several pens on one sheet, headings in red and formulas in green for example. The plotter stops and asks for the next
  one.
- Search in all notes at once.
- Notes, fonts and settings are saved as one file and can be put back from it.
- Sheets are saved as a PDF, just as the plotter will write them.
- Hot keys: Ctrl+/ (Cmd+/ on a Mac) shows them all, and each can be changed.
- The window can be made larger or smaller. The side panels and the text field are pulled by the edge to a handy size.

### If you have version 0.3

Press *Update* in the old program: it downloads the new one and puts it in its own place. A window opens; close the
old tab in the browser, nothing answers it any more. PlotScribe (before 0.3.0) does not find the update: download the
file yourself, the calibration is taken over.

**What stays:** notes with their earlier versions, the draft, your own fonts, the calibration and an unfinished sheet.
They are in the folder `.vecscribe`, and the new program reads the same files. The zero is set after every connection,
as before.

**What is gone:**

- the page in the browser, and with it working from a phone or another computer. If VecScribe runs on a computer
  without a screen, do not update it: the new program needs a desktop. A plotter at another computer is reached
  through `VecScribe-bridge`;
- updating with one button: the program tells of a new version and opens its page, and you download the file yourself;
- pasting a picture from the clipboard: add it with the button or drop it on the window;
- installing with `pip`, and the file `bridge.py`. `VecScribe-bridge` takes its place and needs no Python;
- commands in `VecScribe.exe` on Windows: they are in `VecScribe-cli-windows-x64.exe` now.

### Which file to take

| System | File |
|---|---|
| Windows 10 and 11 | `VecScribe-setup-windows-x64.exe`, or without installing `VecScribe-windows-x64.exe` |
| Mac with Apple silicon | `VecScribe-macos-arm64.app.zip` |
| Mac with an Intel processor | `VecScribe-macos-x64.app.zip` |
| Linux on x64 (glibc 2.35 or newer) | `VecScribe-linux-x64.tar.gz` |
| Linux on ARM64 (glibc 2.35 or newer) | `VecScribe-linux-arm64.tar.gz` |

The program is not signed with a paid certificate, so the system asks before it opens it for the first time.
**Windows:** *More info*, then *Run anyway*. **macOS:** try to open it, then go to *System Settings*, *Privacy &
Security* and press *Open Anyway* at the bottom. **Linux:** if the file does not start, `chmod +x VecScribe`.

### Known limits

- Windows 11 with Smart App Control switched on may not open an unsigned program at all.
- A board with GRBL 1.1 is needed. Tried on Grbl_ESP32 1.3a; not all other boards with GRBL 1.1 have been tried.
- On Linux the buttons that open files need `zenity` or `kdialog`, and reading the text of a photo needs
  `tesseract-ocr`.
- If the old program on a Mac has updated itself, Finder goes on showing the old version number. The settings of the
  program show the right one; to put it right in Finder too, replace the program with the one from the `.app.zip`.
