# Сборка Smooth Liquid

Для установки готовой программы достаточно [одного EXE](https://github.com/Startupingarage/smooth-liquid/releases/latest/download/Smooth-Liquid-Setup.exe). Этот файл описывает сборку из исходников на Windows 11 x64.

## Инструменты

- Rust stable для x86_64 Windows и Cargo. При подготовке версии 0.5.23 использовался Rust 1.101.0, целевая платформа `x86_64-pc-windows-gnu`.
- Для MSVC нужны инструменты сборки C++ и Windows SDK с компилятором ресурсов `rc.exe`. Команды запускаются в Developer PowerShell.
- Для GNU нужны MinGW-w64 и `windres.exe` в PATH. Если используется автономный Rust GNU без препроцессора C, передайте `-StandaloneGnu`. В таком режиме скрипт собирает [небольшой адаптер](tools/smooth-windres.rs) для полностью сформированного файла ресурсов.
- При первой сборке Cargo загружает зависимости по файлу `Cargo.lock` рабочего пространства Liquid. Скрипт [Prepare-Modules.ps1](tools/Prepare-Modules.ps1) загружает fd и dust, сверяет SHA-256 архивов и EXE. После проверки утилиты сжимаются в формате DEFLATE. При извлечении программа проверяет размер и хеш каждого EXE.
- [Prepare-RustyFiles.ps1](tools/Prepare-RustyFiles.ps1) загружает [портативный выпуск RustyFiles 1.3.4](https://github.com/gelenmedya/rustyfiles/releases/tag/v1.3.4), сверяет SHA-256 архива, исполняемого файла и текст лицензии. В установщик входят сжатый `rustyfiles.exe` и лицензия. Исходный код менеджера находится [у разработчика](https://github.com/gelenmedya/rustyfiles/tree/v1.3.4).
- [Build.ps1](tools/Build.ps1) встраивает RustyFiles, fd, dust, лицензии, обои и шейдеры в установщик. Для `-Offline` подготовьте кеш Cargo, fd и dust, а также локальную сборку RustyFiles для Liquid или архив `bundled/rustyfiles/rustyfiles-win-Portable.zip`.
- Перед первым прямым вызовом Cargo выполните `.\tools\Build.ps1`. Повторите этот шаг при изменении модуля или общего графического кода.

## RustyFiles с обновлением оформления в открытых окнах

Для сборки установщика с общим оформлением используйте отдельную копию исходников [RustyFiles 1.3.4](https://github.com/gelenmedya/rustyfiles/tree/2b7940947639e814be8354182bf47145d4df56d2). Скрипт проверяет ревизию, добавляет [интеграцию оформления](tools/rustyfiles/liquid_style.rs) и [изменения интерфейса и шейдера стекла](tools/rustyfiles/style.patch). Зависимости берутся из файла блокировки менеджера. Для сборки нужны инструменты разработчика RustyFiles, включая компилятор C/C++ и компилятор шейдеров Windows SDK. Для GNU укажите путь к компилятору FXC в переменной `GPUI_FXC_PATH`. Скрипт изменяет только выделенную копию исходников менеджера и папку сборки.

```powershell
$work = Join-Path $env:TEMP ('liquid-module-' + [guid]::NewGuid().ToString('N'))
$source = Join-Path $work 'rustyfiles'
$bundle = Join-Path $work 'bundle'
git clone --branch v1.3.4 --depth 1 https://github.com/gelenmedya/rustyfiles.git $source
if ($LASTEXITCODE) { throw 'Clone failed' }
.\tools\rustyfiles\Build.ps1 -Source $source -Destination $bundle
.\tools\Build.ps1 -RustyFilesBundle $bundle
```

Для сборки менеджера скрипт задает `opt-level = "s"`, `lto = "off"` и `codegen-units = 8`, чтобы установщик укладывался в лимит автообновления 64 МиБ. Эти параметры действуют только при сборке модуля. В установщик попадают сжатый менеджер и лицензия. Установщик сверяет размер и SHA-256 перед первым запуском и при каждом последующем обращении. Для тестов менеджера с обновлением темы передайте путь к этому же комплекту через `$env:SMOOTH_RF_PAYLOAD = $bundle` перед запуском Cargo. Сценарий `app::win_panels_over_fullscreen` проверяет смену темы без замены окна на отдельном рабочем столе с пустым тестовым профилем.

На машине с Windows 11 переменная процесса `SMOOTH_COMPAT_WIN10=1` принудительно включает совместимый путь. Она не включает неподдерживаемые функции на старой системе. Такая проверка не заменяет запуск на Windows 10.

## Сборка с портативным RustyFiles

Без параметра `-RustyFilesBundle` используется проверенный портативный выпуск разработчика. В этой конфигурации для применения темы нужно заново открыть менеджер. Коррекцию яркости и насыщенности фона в шейдере обеспечивает только сборка для Liquid.

Откройте PowerShell в корне исходников и выполните

```powershell
.\tools\Build.ps1
```

Вариант для автономного GNU с уже загруженными зависимостями

```powershell
.\tools\Build.ps1 -StandaloneGnu -Offline
```

В папке `dist` появятся `Smooth-Liquid-Setup.exe` и `SHA256SUMS.txt`. Скрипт проверяет ресурсы Windows, вывод версии и лимит 64 МиБ для совместимости с обновлением предыдущих версий. По умолчанию скрипт убирает из двоичного файла путь к профилю сборщика и текущее время компоновки. Если заданы свои параметры в `RUSTFLAGS` или `CARGO_ENCODED_RUSTFLAGS`, скрипт оставляет их без изменений. Сборка сама по себе не запускает панель, не создает ярлыки и ничего не публикует.

Для повторной сборки только оболочки с подготовленными модулями и компилятором ресурсов достаточно `cargo build --release --locked -p smooth-shell --bin smooth`. Установщик и приложение используют один исполняемый файл. При запуске из скачанного файла без параметров открывается выбор режима. Из папки `%LOCALAPPDATA%\Programs\Smooth Liquid` установленное приложение запускается сразу.

### Параметры запуска

- `--try` запускает пробный режим рядом с панелью Windows.
- `--portable` запускает обычный режим прямо из текущего файла. Данные по умолчанию сохраняются в профиле.
- `--install` устанавливает программу для текущего пользователя и запускает ее.
- `--install-only` выполняет установку без запуска.
- `--quit` закрывает экземпляр с тем же каталогом данных.
- `--restore` возвращает панель Windows и отключает ее замену в работающем экземпляре.
- `--login` запускает включенный в настройках экземпляр при входе и не открывает настройки при повторном вызове.
- `--uninstall` открывает диалог удаления.
- `--version` выводит имя и версию.

Для отдельного тестового профиля задайте переменную `SMOOTH_LIQUID_HOME` в текущем процессе. Она меняет каталог данных, но не расположение программы или записей установки.

## Модули главной панели

Зависимости закреплены в `Cargo.lock`. Для карточки Steam используется [steamlocate](https://github.com/WilliamVenner/steamlocate-rs), для событий в папке «Загрузки» используется [notify](https://github.com/notify-rs/notify). Сборщик счетчиков дисков адаптирован из [rtop](https://github.com/freddiehaddad/rtop/blob/master/src/collect/disk.rs). Вызовы PDH и управление приоритетом текущего потока выполняются через [windows-rs](https://github.com/microsoft/windows-rs). Отдельные службы, драйверы и фоновые процессы для карточек не нужны.

Значения по умолчанию в разделе `[modules.activity]` файла `config.toml`

```toml
[modules.activity]
rtop = false
steamlocate = true
notify = false
background_io = false
```

Команда `smooth.exe --render activity-all activity.png ru scale=1.5` создает снимок главной панели с демонстрационными данными. Для одного модуля Steam укажите `activity`, для панели без модулей укажите `activity-none`. Для отдельного календаря используется `month`.

Снимки для README создаются из демонстрационного профиля. Запускайте команды из корня репозитория.

```powershell
.\dist\Smooth-Liquid-Setup.exe --render settings-modules docs\modules.png ru scale=1.5 wall=artwork\grey.png accent=#66f5ae
.\dist\Smooth-Liquid-Setup.exe --render activity-all docs\activity.png ru scale=1.5 wall=artwork\sea.png accent=#4ade80
.\dist\Smooth-Liquid-Setup.exe --render activity-download docs\central.png ru scale=1.5 wall=artwork\sea.png accent=#4ade80
.\dist\Smooth-Liquid-Setup.exe --render activity-disks docs\disk-activity.png ru scale=1.5 wall=artwork\grey.png accent=#66f5ae
```

## Проверка

```powershell
cargo fmt --all --check
cargo test --release --locked -p smooth-core -p smooth-compose -p smooth-platform -p smooth-shell -- --test-threads=1
```

В автономной среде GNU без препроцессора перед тестами выполните сборку с `-StandaloneGnu` и задайте в том же терминале

```powershell
$env:SMOOTH_WINDRES_REAL = (Get-Command windres.exe).Source
$env:WINDRES = (Resolve-Path .\target\smooth-windres.exe).Path
```

Если задан `CARGO_TARGET_DIR`, замените `.\target` его значением. Тест установки работает в дочернем процессе с временными каталогами и изолированной копией реестра.

Дополнительные проверки зависят от окружения. Первая создает собственное окно и проверяет смену цвета через Windows Graphics Capture и Direct3D. Вторая проверяет список игр. Третья получает слои рабочего стола с подключенных мониторов в памяти.

```powershell
cargo test --release --locked -p smooth-compose follows_its_own_test_window -- --ignored --nocapture
cargo test --release --locked -p smooth-platform games_windows_has_seen_are_listed -- --ignored
cargo test --release --locked -p smooth-platform paints_only_the_desktop_in_memory -- --ignored --nocapture
```

### Проверка полноэкранного режима и смены экранов

Следующую проверку запускайте на отдельном рабочем столе Windows с работающим композитором и видеокартой. Тест использует пустой временный профиль, открывает собственные окна и вызывает обработчик Win внутри приложения. Разрешение и расположение экранов Windows сохраняются.

```powershell
$savedTest = $env:SMOOTH_TEST
$savedHome = $env:SMOOTH_LIQUID_HOME
try {
    $env:SMOOTH_TEST = '1'
    $env:SMOOTH_LIQUID_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
    cargo test --release --locked -p smooth-shell --bin smooth app::win_panels_over_fullscreen -- --ignored --exact --nocapture --test-threads=1
} finally {
    $env:SMOOTH_TEST = $savedTest
    $env:SMOOTH_LIQUID_HOME = $savedHome
}
```

При двух подключенных мониторах тест четыре раза меняет список экранов панели. При одном мониторе он пересоздает окна на нем. В обоих случаях тест проверяет сброс захвата мыши и наведения, откладывание автоустановки, матовую подложку раскрытых панелей и возврат GPU-стекла. Для проверки физического переподключения подключите второй экран, отключите его и снова подключите. Проверьте перемещение указателя между экранами и открытие панелей.

### Настройки и рабочий стол

- Проверьте перемещение и изменение размера окна настроек, сворачивание, возврат к открытому разделу и щелчок вне окна. Тест `app::win_panels_over_fullscreen` проверяет эти переходы на отдельном рабочем столе Windows.
- В разделе «Оформление» откройте цветовой круг. Сравните ввод `#4ade80` и `74, 222, 128`. Отмените изменение. Убедитесь, что исходный оттенок сохранился. После применения и перезапуска проверьте цвет еще раз.
- На тестовом профиле откройте локальное изображение и сравните режимы заполнения кадра, вписывания и исходного размера. Проверьте границы на портретном и горизонтальном мониторах. Сверьте хеш оригинала до и после применения.
- Для проверки видеообоев используйте отдельную интерактивную тестовую машину с Windows Media Foundation. Проверьте запуск, повтор, паузу, восстановление и возврат к статическим обоям. Поддержка фонового окна зависит от версии Explorer. Не запускайте тесты с пометкой `guest_` на рабочем компьютере.
- Для проверки RustyFiles дважды наведите указатель на папку, дождитесь подсказки и уведите указатель. После закрытия не должно оставаться ее скрытого окна поверх приложений. Проверьте первое и повторное открытие контекстного меню, затем откройте «Свойства» через Alt+Enter.

### Проверка кнопок у края экрана

1. Откройте настройки панели. Выберите **Никогда** для общего автоскрытия и выключите скрытие в браузере. Включите **Скрывать в развернутых приложениях**.
2. Разверните редактор с кнопкой внизу. Убедитесь, что капсулы исчезли. Нажмите на кнопку в пределах прежней области панели. Если кнопка доходит до края, проверьте нажатие на последней строке пикселей.
3. Быстро коснитесь края курсором и отведите его. Панель должна остаться скрытой. Задержите курсор у края, откройте «Пуск» и уведите курсор. Панель должна скрыться после закрытия меню. При перетаскивании с зажатой кнопкой мыши панель не должна появляться.
4. Верните окну обычный размер и закрепите его на половине экрана. В обоих случаях панель должна быть видна. Перенесите развернутое окно на второй монитор. Проверьте, что капсулы исчезли только на нем.
5. Перезапустите программу. Проверьте сохранение обеих настроек и возможность отключить скрытие через меню часов.

### Проверка панели в браузере

1. В режиме «Виджеты» разверните браузер с контрастным текстом у нижнего края. Проверьте матовые капсулы и обычное стекло после восстановления размера окна.
2. Перенесите развернутый браузер на другой монитор. Проверьте, что эффект следует за окном. Разместите окно на половине экрана и убедитесь, что вернулось обычное стекло.
3. Правой кнопкой нажмите на часы и включите скрытие в браузере. Вызовите панель с края экрана, откройте «Пуск» и уведите курсор. После закрытия меню и ухода курсора панель должна скрыться.
4. Повторите показ у края в режиме F11, сверху и снизу. После перезапуска убедитесь, что настройка сохранилась. Отключите ее в разделе «Панель».

## Проверка готового установщика

Тест копирует указанный файл во временный профиль с пробелами и кириллицей в пути. В дочернем процессе он изолирует HKCU, устанавливает и восстанавливает программу, затем запускает установленный EXE с одним System32 в PATH. Проверяются файлы модуля, чтение каталога, поиск по имени с кириллицей и квадратными скобками, вычисление размеров и сохранение темы. Для теста используйте только собственную проверенную сборку.

```powershell
$previousRelease = $env:SMOOTH_QA_RELEASE
try {
    $env:SMOOTH_QA_RELEASE = (Resolve-Path .\dist\Smooth-Liquid-Setup.exe).Path
    cargo test --release --locked -p smooth-shell --bin smooth install_repair_and_remove_in_private_hive -- --test-threads=1 --nocapture
} finally {
    $env:SMOOTH_QA_RELEASE = $previousRelease
}
```

## Примеры из README

[Обзор Smooth Liquid](docs/smooth-liquid.mp4) длится 16 секунд. На странице он воспроизводится как [зацикленный WebP](docs/smooth-liquid.webp). Если в системе включено ограничение движения, браузер показывает [первый кадр](docs/smooth-liquid-still.webp). В [выпуске 0.5.23](https://github.com/Startupingarage/smooth-liquid/releases/tag/v0.5.23) остается отдельный 50-секундный ролик о RustyFiles.

Для каждого из 33 примеров в [docs/demos](docs/demos) есть три файла с одним именем. MP4 содержит запись с подсказками в H.264 без звука при 24 кадрах/с. WebP с тем же именем показывает действие прямо на странице, а файл с окончанием `-still.webp` содержит один кадр. Карточку Steam показывает тестовая сцена. Остальные примеры записаны в Windows 10 с тестовыми файлами. [Измерения времени](docs/benchmarks.md) проводились отдельно от записи экрана.

Перед заменой проверьте, что в кадре только демонстрационные данные, сочетания клавиш совпадают с текущей версией, а подсказки не закрывают результат. Превью и файл MP4 должны показывать один сценарий. Материалы из `docs` не упаковываются в установщик.

### Как собрать 16-секундный обзор

[Генератор ролика](crates/shell/src/render/tour.rs) компилируется только для тестов. Он применяет шейдеры Liquid к встроенным фонам, рисует интерфейс с демонстрационными данными и передает кадры в FFmpeg. В сценах RustyFiles используются [четыре снимка тестовой папки](tools/tour) с одной и двумя панелями, выделенным файлом и быстрым просмотром. Рабочий стол пользователя в кадр не попадает.

Нужны Windows с Direct3D и `ffmpeg.exe` с кодировщиками `libx264`, `libwebp` и `libwebp_anim` в `PATH`. Выберите новую папку для результата. Команды сохраняют исходный кадр и MP4, затем [скрипт сборки превью](tools/Build-Preview.ps1) создает оба файла WebP. Готовые файлы в `docs` замените после проверки.

```powershell
$previousDir = $env:LIQUID_TOUR_DIR
$previousProofs = $env:LIQUID_TOUR_PROOFS
try {
    $env:LIQUID_TOUR_DIR = Join-Path $PWD 'dist\tour'
    $env:LIQUID_TOUR_PROOFS = $null
    cargo test --release --locked -p smooth-shell --bin smooth render::tour::render_tour -- --ignored --exact --nocapture --test-threads=1
    if ($LASTEXITCODE) { throw 'Tour render failed' }
    .\tools\Build-Preview.ps1 -Directory $env:LIQUID_TOUR_DIR
} finally {
    $env:LIQUID_TOUR_DIR = $previousDir
    $env:LIQUID_TOUR_PROOFS = $previousProofs
}
```

- `smooth-liquid.mp4` содержит 960 кадров H.264 без звука, 1920 × 1080 при 60 кадрах/с.
- `smooth-liquid.webp` показывает те же 16 секунд при 1024 × 576 и 15 кадрах/с. Последний план плавно возвращается к первому. Проверьте, что размер не превышает 4,5 МБ.
- `smooth-liquid-still.webp` содержит один кадр 1440 × 810. Скрипт берет его из `frame-start.png`.

Для раскадровки укажите отдельную папку, задайте `$env:LIQUID_TOUR_PROOFS = '1'` и запустите только команду Cargo. Она сохранит 48 кадров от `frame-00.png` до `frame-47.png` с интервалом в треть секунды. Короткие переходы проверьте отдельно в MP4.

## Иллюстрация и обои

Команда для демонстрации интерфейса на вымышленных данных без захвата экрана

```powershell
.\dist\Smooth-Liquid-Setup.exe --render overview overview.png ru wall=artwork\violet.png cover=artwork\coral.png scale=1.2 accent=#8ee0fd
.\dist\Smooth-Liquid-Setup.exe --render settings-bar browser.png ru wall=artwork\grey.png scale=1.5 accent=#66f5ae
```

Фоны уже включены в дерево исходников. При необходимости их можно сгенерировать заново из [графического кода Smooth](film/src/silk.glsl). Требуются Python с `moderngl`, `numpy`, `Pillow` и OpenGL 4.3. Команда `python tools/silk-4k.py` заново запишет восемь файлов в `artwork`.
