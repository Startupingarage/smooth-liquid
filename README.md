<h1 align="center">Smooth Liquid</h1>
<p align="center">
  Плавающая панель задач, файловый менеджер и рабочие зоны для Windows.<br>
  <strong>Windows 11 и Windows 10 22H2 · x64</strong>　·　Русский, English, Polski
</p>
<p align="center">
  <strong><a href="https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid-Setup.exe">Скачать 0.5.20 для Windows x64</a></strong>　·
  <a href="https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid.mp4">Смотреть 32 секунды</a>　·
  <a href="#english">English</a>
</p>

<a href="https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid.mp4">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/cover.png">
    <img src="docs/tour.webp" width="100%" alt="Smooth Liquid. От приветствия и таймера до карточки Steam, двух папок в RustyFiles и раскладки окон">
  </picture>
</a>
<p align="center">
  <a href="docs/cover.png">Обложка без анимации</a>　·
  <a href="https://github.com/Startupingarage/smooth-liquid/releases/tag/v0.5.20">Выпуск 0.5.20</a>　·
  <a href="https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/SHA256SUMS.txt">SHA-256</a>　·
  <a href="BUILDING.md">Сборка</a>　·
  <a href="CHANGES.md">История изменений</a>
</p>

## Первый запуск

1. Скачайте **[Smooth-Liquid-Setup.exe](https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid-Setup.exe)**. Размер файла — 55,4 МиБ. Все модули уже внутри. Учетная запись GitHub и права администратора не нужны. Если запущен оригинальный Smooth, сначала выйдите из него через меню панели.
2. Выберите **Попробовать без установки**, чтобы посмотреть интерфейс. Панель задач Windows, открытие папок и системные сочетания клавиш останутся на месте.
3. Для постоянной работы выберите **Установить и запустить**. Если уже пробуете Liquid, закройте пробную версию и снова откройте EXE. Ярлык появится в меню «Пуск».

**По умолчанию панель находится снизу.** В развернутом окне она прячется. Задержите указатель у самого края экрана на четверть секунды. Правый щелчок по часам открывает меню с настройками и выходом.

<details>
<summary><strong>Как проверить установщик перед запуском</strong></summary>

В папке с установщиком откройте PowerShell и вычислите SHA-256.

```powershell
Get-FileHash .\Smooth-Liquid-Setup.exe -Algorithm SHA256
```

Сравните полученное значение со строкой установщика в [SHA256SUMS.txt](https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/SHA256SUMS.txt). Если значения различаются, не запускайте файл. Установщик пока без цифровой подписи издателя.

</details>

## Что изменилось в 0.5.20

Теперь для разбора сбоя достаточно одного ZIP. Откройте **Настройки → Диагностика** и нажмите **Сохранить логи**. По умолчанию в отчет попадут последние семь дней. Для более старых событий выберите **Вся история**.

<details>
<summary><strong>Как подготовить отчет и что в нем будет</strong></summary>

<p align="center">
  <img src="docs/diagnostics.png" width="780" alt="Раздел Диагностика. Период отчета, переключатель RustyFiles и кнопка сохранения ZIP">
</p>

1. Воспроизведите проблему и запомните примерное время.
2. Если сбой связан с файловым менеджером, оставьте включенным **Добавить журнал RustyFiles**.
3. Выберите папку для ZIP. Откройте внутри файл `diagnostics.txt`, проверьте его и передайте архив тому, кто поможет разобраться. Время в отчете указано в UTC.

Liquid записывает только технические события и числовые показатели. Тексты уведомлений, буфер обмена, имена документов, пути и дампы в отчет не включаются. Для RustyFiles добавляются категории известных событий без исходных сообщений. Ничего не отправляется автоматически.

Журнал Liquid включен по умолчанию. Он занимает до **1 МиБ** и хранит до **32 768 записей**. Когда место заканчивается, новые записи заменяют самые старые. Переключатель **Вести журнал Liquid** останавливает запись, сохраненные события остаются доступны. Собственные журналы RustyFiles хранятся отдельно.

</details>

Для обновления выберите **Настройки → Обновления → Проверить сейчас** или запустите установщик поверх текущей версии.

## Что под рукой

<p align="center">
  <a href="docs/overview.png"><img src="docs/overview.png" width="100%" alt="Главная панель с музыкой, задачами и быстрыми настройками в Windows 11"></a>
</p>

- **Приветствие** открывает таймер, задачи, буфер обмена, уведомления и карточки модулей. Для календаря нажмите на часы.
- **Четыре точки** открывают «Пуск» с поиском и закрепленными приложениями. Полоска рядом со значком обозначает активное окно, точка — запущенное приложение.
- **[Раскладка рядом с часами](docs/input-language.png)** показывает язык ввода активного окна. Сеть и звук открывают быстрые настройки. Нажмите **В фоне** или <kbd>Win</kbd> + <kbd>B</kbd>, чтобы развернуть значки фоновых приложений.
- **Правый щелчок по капсуле** открывает настройку состава панели. Можно добавить диск, сеть или обои и перенести панель наверх.

## Файлы в двух панелях

Нажмите на зеленую папку рядом с «Пуском» или используйте <kbd>Win</kbd> + <kbd>E</kbd>. Встроенный [RustyFiles](https://github.com/gelenmedya/rustyfiles) открывается в своем окне. Его тема, шрифт и акцент меняются вместе с Liquid. У отдельно установленного RustyFiles свой профиль.

<a href="tools/tour/rf-dual.png"><img src="tools/tour/rf-dual.png" width="100%" alt="Две папки в одном окне RustyFiles. Слева Студия, справа Экспорт"></a>

- <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>D</kbd> — две папки рядом.
- <kbd>Пробел</kbd> — открыть или закрыть [предпросмотр выбранного файла](tools/tour/rf-preview.png).
- **ZIP, RAR и 7z** открываются как папки. Для поиска по имени в подпапках и оценки размеров откройте **Быструю панель** в разделе **Модули**. В нее встроены [fd](https://github.com/sharkdp/fd) и [dust](https://github.com/bootandy/dust).

<details>
<summary><strong>Как выбрать, что открывает папки и Win+E</strong></summary>

Нажмите правой кнопкой на зеленую папку. В разделе **Настройки → Модули** есть два независимых переключателя.

- **По умолчанию для локальных папок** задает действие двойного щелчка по обычной папке, в том числе на рабочем столе. Корни дисков, специальные папки и сетевые пути остаются за Windows. Liquid сохраняет уже выбранный сторонний обработчик.
- **Открывать по Win+E** управляет сочетанием клавиш.

В новой установке оба параметра включены. Они действуют во время работы полной версии Liquid. Если обновляетесь с 0.5.17 или более ранней версии и раньше выбрали RustyFiles, оба параметра однократно включатся даже после ручного отключения. При обновлении с 0.5.18 Liquid сохраняет ваш выбор. Можно выключить один или оба переключателя и сохранить доступ к RustyFiles через зеленую папку.

</details>

## Пока Steam обновляет игру

Нажмите на капсулу с приветствием. Внизу видны только включенные карточки. По умолчанию активна **Steam**. Правый щелчок по карточке открывает **Настройки → Модули**.

<p align="center">
  <a href="docs/central.png"><img src="docs/central.png" width="55%" alt="Главная панель с одной карточкой загрузки Steam"></a>
  <a href="docs/activity.png"><img src="docs/activity.png" width="41%" alt="Главная панель со всеми четырьмя модулями"></a>
</p>

- **Steam** показывает библиотеки, этап обновления игры и свободное место на диске загрузки. Нажмите, чтобы открыть загрузки клиента. Liquid читает локальные данные Steam, вход в аккаунт не нужен.
- **Активность дисков** показывает скорость чтения и записи, задержку и очередь. Нажмите, чтобы [посмотреть другие диски](docs/disk-activity.png). Счетчики работают только при открытой панели или деталях диска.
- Карточка **Загрузки** показывает последнее изменение в папке «Загрузки». Пока модуль включен, Liquid получает события от Windows и хранит одно последнее событие в памяти.
- **Фоновые задачи** снижают приоритет фоновой работы самого Liquid, например поиска приложений. Скоростью установки игр и настройками Steam модуль не управляет.

<details>
<summary><strong>Настройки модулей и контроль памяти</strong></summary>

![Два параметра открытия папок и четыре модуля с настройками по умолчанию](docs/modules.png)

Нажмите на показатель процессора или памяти, чтобы увидеть самые активные приложения. Кнопка со спидометром в правом верхнем углу открывает диспетчер задач Windows.

В виджете **Память → Освободить** выберите свернутое окно, сверьте заголовок и нажмите **Закрыть окно**. Приложение получит обычную просьбу о закрытии. Оно может запросить сохранение или остаться в трее. Liquid не завершает процессы принудительно и не сбрасывает системный кеш.

</details>

## Окна и стекло

<a href="docs/zones.png"><img src="docs/zones.png" width="100%" alt="Шесть схем размещения окон с подсвеченной областью"></a>

**Чтобы поставить два окна рядом**, возьмите окно за заголовок и доведите указатель до самого верха экрана, вне углов. Наведите его на ячейку схемы и отпустите кнопку мыши после подсветки области. <kbd>Esc</kbd> отменит выбор.

В разделе **Настройки → Панель → Зоны окон** можно оставить все шесть схем, выбрать одну для каждого экрана или отключить зоны. Для вертикального монитора схемы поворачиваются.

<details>
<summary><strong>Как избежать двух полосок с макетами в Windows 11</strong></summary>

Оставьте системные макеты и включите в Liquid режим **Shift**. Для вызова зон удерживайте <kbd>Shift</kbd> во время переноса окна.

Если хотите вызывать Liquid только у верхнего края, откройте **Параметры Windows → Система → Многозадачность → Прикрепить окна**. Снимите флажок показа макетов при перетаскивании окна к верхней части экрана. В Liquid выберите **Сверху**. В Windows 10 достаточно выбрать **Сверху** в самом Liquid.

[Открыть настройки панели и зон](docs/browser.png)

</details>

<details>
<summary><strong>Какое стекло выбрать для своего компьютера</strong></summary>

Откройте **Настройки → Оформление → Пресеты стекла**.

- **Эконом** — сплошной фон без размытия и захвата окон.
- **Матовый** — мягкое размытие без преломления.
- **Liquid** — живое стекло с преломлением по краям в Windows 11.
- **Свой** — сохраненные ручные настройки фона, тонировки и преломления.

При первой установке на адаптер с 2 ГБ выделенной видеопамяти или меньше Liquid выбирает матовый фон. Так же программа поступит, если сведения об адаптере недоступны.

В **Windows 11** для RustyFiles есть отдельный параметр **Модули → Стекло окна**. В режиме **Авто** при запуске учитываются объем видеопамяти и нагрузка на графические очереди. При нагрузке от 85%, объеме памяти до 2 ГБ включительно или недоступных данных включается матовый режим.

В **Windows 10** панель использует рабочий стол или обои. Захват окон отключен. У RustyFiles будет матовый фон, а если в системе выключена прозрачность — сплошной.

![Пресеты и цвета в разделе «Оформление»](docs/presets.png)

</details>

## Частые вопросы

<details>
<summary><strong>Что делать, если панель закрывает кнопки или пропадает в игре?</strong></summary>

В разделе **Настройки → Панель** отдельно настраивается скрытие в развернутых приложениях и браузерах. При чистой установке оба переключателя включены. Панель реагирует на развернутое окно только на его мониторе. Для вызова подведите указатель к тому краю экрана, где закреплена панель.

В разделе **Настройки → Общие** по умолчанию включено **Скрывать в играх**. При распознавании полноэкранной игры панель скрывается и освобождает сочетания клавиш. После подключения монитора дождитесь обновления экранов в Windows и подведите указатель к краю заново.

</details>

<details>
<summary><strong>Как работают обновления?</strong></summary>

В разделе **Настройки → Обновления** доступны **Искать обновления**, **Автообновление** и **Проверить сейчас**. В новом профиле оба переключателя включены, при обновлении сохраняется ваш выбор. В пробном режиме доступна ручная установка.

Liquid проверяет стабильные выпуски на GitHub при запуске и затем раз в шесть часов. Перед заменой EXE программа сверяет размер файла, SHA-256 и номер версии. Она ждет закрытия панелей, выхода из полноэкранного режима и завершения фокусировки. Если новый процесс не сможет запуститься, предусмотрен откат.

</details>

<details>
<summary><strong>Какие данные использует Liquid?</strong></summary>

Для живого стекла в Windows 11 Liquid использует Windows Graphics Capture. Кадры обрабатываются на компьютере, не сохраняются на диск и не отправляются в сеть. Windows может запросить разрешение на захват без рамки. Если не хотите использовать захват, выберите **Эконом**.

История буфера обмена и чтение лимитов T3 Code и Codex по умолчанию выключены. Claude Code подключается отдельно. Обновления запрашиваются у GitHub. Погода, календари и активность GitHub используют сеть после настройки.

</details>

<details>
<summary><strong>Как вернуть панель Windows и удалить Liquid?</strong></summary>

Нажмите правой кнопкой на часы и выберите **Выйти из Smooth Liquid**. Завершение работы возвращает панель Windows. Если Liquid перестал отвечать, вспомогательный процесс восстанавливает ее автоматически.

Вручную вернуть стандартную панель можно из PowerShell.

```powershell
$app = Join-Path $env:LOCALAPPDATA 'Programs\Smooth Liquid\smooth.exe'
& $app --quit
& $app --restore
```

Для удаления откройте **Параметры Windows → Приложения**. Выберите **Установленные приложения** в Windows 11 или **Приложения и возможности** в Windows 10. Найдите **Smooth Liquid** и нажмите **Удалить**. Программа отдельно спросит, удалить ли настройки, заметки и списки из `%LOCALAPPDATA%\Smooth Liquid`.

</details>

## English

**[Download Smooth Liquid 0.5.20 for Windows x64](https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid-Setup.exe)** · [32-second tour](https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid.mp4) · [SHA-256](https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/SHA256SUMS.txt)

Smooth Liquid is a floating taskbar for Windows 11 and Windows 10 22H2. It includes a Start menu, media controls, window layouts and RustyFiles. The interface is available in English, Russian and Polish.

1. Run the single installer. Choose **Try without installing** to keep your Windows taskbar and shortcuts, or **Install and start** for daily use. The installer is unsigned. Verify its SHA-256 before running it.
2. Hold the pointer at the bottom edge to reveal the bar. Click the greeting for tasks and Steam downloads or the clock for your calendar. Right-click the clock for settings and exit.
3. Open the green folder. Press **Ctrl+Shift+D** for two panes and **Space** for a quick preview. **Settings → Modules** has separate switches for Win+E and opening local folders. Both are on for new installs. Upgrading a RustyFiles profile from 0.5.17 or older enables both once. Later updates respect your choices.

4. Open **Settings → Diagnostics → Save logs** to save one ZIP covering the last seven days or all retained events. The Liquid journal is capped at 1 MiB. RustyFiles event categories are optional. Inspect `diagnostics.txt` before sharing. Nothing is sent automatically.

Windows 11 supports live window refraction. Windows 10 uses the desktop background and a frosted file manager. Automatic updates are enabled for new installations. To go back to the Windows taskbar, exit Smooth Liquid from the clock menu.

## Исходный код и лицензия

Smooth Liquid — независимая модификация [Smooth 0.5.0](https://github.com/fursonek/smooth/tree/42bcc18a8b64c7e0c5b82c5d0191aff53a04daea). Версия RustyFiles для Liquid собирается из закрепленной ревизии с [изменениями оформления](tools/rustyfiles). В ролике и иллюстрациях используются демонстрационные данные.

[Сборка и тестирование](BUILDING.md) · [Исходники 0.5.20](https://github.com/Startupingarage/smooth-liquid/releases/download/v0.5.20/Smooth-Liquid-0.5.20-source.zip) · [GPL-3.0-only](LICENSE) · [Сторонние компоненты](THIRD-PARTY-NOTICES.txt)
