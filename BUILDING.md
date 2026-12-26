# Сборка Smooth Liquid

Для установки готовой программы достаточно [одного EXE](https://github.com/Startupingarage/smooth-liquid/releases/latest/download/Smooth-Liquid-Setup.exe). Этот файл описывает сборку из исходников на Windows 11 x64.

## Инструменты

- Rust stable для x86_64 Windows и Cargo. При подготовке версии 0.5.1 использовался Rust 1.101.0, целевая платформа `x86_64-pc-windows-gnu`.
- Для MSVC нужны инструменты сборки C++ и Windows SDK с компилятором ресурсов `rc.exe`. Команды запускаются в Developer PowerShell.
- Для GNU нужны MinGW-w64 и `windres.exe` в PATH. Если используется автономный Rust GNU без препроцессора C, передайте `-StandaloneGnu`. В таком режиме скрипт собирает [небольшой адаптер](tools/smooth-windres.rs) для полностью сформированного файла ресурсов.
- При первой сборке Cargo загружает зависимости из `Cargo.lock`. В программе нет внешних шейдеров или обоев, которые требуется скачать после установки.

## Выпуск

Откройте PowerShell в корне исходников и выполните

```powershell
.\tools\Build.ps1
```

Вариант для автономного GNU с уже загруженными зависимостями

```powershell
.\tools\Build.ps1 -StandaloneGnu -Offline
```

В папке `dist` появятся `Smooth-Liquid-Setup.exe` и `SHA256SUMS.txt`. Скрипт проверяет ресурсы Windows и вывод версии. По умолчанию скрипт убирает из двоичного файла путь к профилю сборщика и текущее время компоновки. Если заданы свои параметры в `RUSTFLAGS` или `CARGO_ENCODED_RUSTFLAGS`, скрипт оставляет их без изменений. Сборка сама по себе не запускает панель, не создает ярлыки и ничего не публикует.

Для обычной конфигурации с готовым компилятором ресурсов достаточно `cargo build --release --locked -p smooth-shell --bin smooth`. Установщик и приложение используют один исполняемый файл. При запуске из скачанного файла без параметров открывается выбор режима. Из папки `%LOCALAPPDATA%\Programs\Smooth Liquid` установленное приложение запускается сразу.

### Параметры запуска

- `--try` запускает пробный режим рядом с панелью Windows.
- `--portable` запускает обычный режим прямо из текущего файла. Данные по умолчанию сохраняются в профиле.
- `--install` устанавливает программу для текущего пользователя и запускает ее.
- `--install-only` выполняет установку без запуска.
- `--quit` закрывает экземпляр с тем же каталогом данных.
- `--restore` восстанавливает панель Windows по сохраненному состоянию.
- `--uninstall` открывает диалог удаления.
- `--version` выводит имя и версию.

Для отдельного тестового профиля задайте переменную `SMOOTH_LIQUID_HOME` в текущем процессе. Она меняет каталог данных, но не расположение программы или записей установки.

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

Две проверки требуют подходящего компьютера. Первая создает собственное небольшое окно и проверяет смену его цвета через Windows Graphics Capture и Direct3D. Вторая проверяет список игр на компьютере, где запускали игры.

```powershell
cargo test --release --locked -p smooth-compose follows_its_own_test_window -- --ignored --nocapture
cargo test --release --locked -p smooth-platform games_windows_has_seen_are_listed -- --ignored
```

## Иллюстрация и обои

Команда для демонстрации интерфейса на вымышленных данных без захвата экрана

```powershell
.\dist\Smooth-Liquid-Setup.exe --render overview overview.png ru wall=artwork\sea.png cover=artwork\coral.png scale=1.5 accent=#99dff7
```

Фоны уже включены в дерево исходников. При необходимости их можно сгенерировать заново из [графического кода Smooth](film/src/silk.glsl). Требуются Python с `moderngl`, `numpy`, `Pillow` и OpenGL 4.3. Команда `python tools/silk-4k.py` заново запишет восемь файлов в `artwork`.
