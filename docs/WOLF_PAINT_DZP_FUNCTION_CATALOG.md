# Wolf Paint DZP — полный реестр функций и рекомендуемые дополнения

> **Current source snapshot:** see [STATUS_REFRESH_2026-12-07.md](STATUS_REFRESH_2026-12-07.md). This historical document contains earlier snapshots; use the linked status for main HEAD `0380b1e` and current CI.

**Проект:** DZP — Dzek Wolf Paint  
**Репозиторий:** https://github.com/WolfCody/Wolf-Paint-DZ  
**Исходный документ:** «Свод Функций Wolf Paint DZ.pdf», 13 страниц, получен 2026-12-07  
**SHA-256 исходного PDF:** `012c52f661f00f91b18a149ee4d43cd99fd58fcb5a01bde8a3ef5a20e4d8e553`  
**Подпись владельца проекта:** 🐾

## Как читать этот документ

Этот реестр следует структуре и формулировкам исходного PDF. Статусы в основном каталоге — это снимок, записанный в PDF на 2026-12-07, а не автоматическое утверждение о состоянии каждого файла сегодня. Историческая таблица CI в исходном PDF сохранена как историческая: последующие PR #81–#83 уже изменили состояние репозитория. Текущее проверенное состояние приводится отдельно в конце и в `PROJECT_CONTEXT.md` / `VERIFICATION.md`.

Оригинальный PDF предоставлен как источник этого реестра. В этой версии репозитория сохранены полная текстовая документация, структура, статусы, ограничения, рекомендации и источники; бинарный PDF-файл в Git-дерево пока не вложен. Контрольная сумма выше позволяет сверить исходный файл.

## Исходная рабочая основа

В документе описана рабочая основа на Kotlin, Jetpack Compose и Rust JNI:
- разреженные растровые тайлы 256 × 256 RGBA8;
- круглая кисть и ластик с накоплением покрытия в `u16`;
- базовые растровые слои;
- undo/redo с бюджетом истории 256 MiB;
- CPU-композитор, выводящий кадр через Android `SurfaceView`;
- галерея документов в памяти.

Архитектурное разделение строгое: Kotlin отвечает за Android UI (Jetpack Compose), `SurfaceView`, SAF, Room и DataStore; Rust — за графику, тайловое хранилище, геометрию штрихов, фильтры и сериализацию проектов. Приложение должно оставаться офлайн и не запрашивать `android.permission.INTERNET`.

## Исторический снимок CI из исходного PDF

PDF фиксирует, что на момент его подготовки последние шесть запусков #175–#180 завершались ошибкой после зелёного #174 (коммит `22a5ae7`). В самом документе это осторожно связывается с проверками R8 для нового JNI-метода кадра редактора; подробные логи на момент подготовки PDF недоступны. Приведённая ниже таблица не переписывает эту историю задним числом.

| Запуск | Контекст по исходному PDF | Исторический результат |
|---|---|---|
| #174 | PR #77, `22a5ae7`; рабочее пространство редактора и элементы управления рисованием | Успешно, 5 мин 57 с |
| #175–#176 | PR #78, `97ee032`; белая страница и FPS | Ошибка, 3 мин 45 с / 2 мин 0 с |
| #177–#178 | PR #79, `6a2deca`; селектор инструментов и восстановление debug FPS HUD | Ошибка, 3 мин 13 с / 3 мин 57 с |
| #179–#180 | PR #80, `03f0889`; ожидания R8 для JNI editor-frame метода | Ошибка, 3 мин 58 с / 3 мин 42 с |

В PDF подчёркивается согласованность `scripts/check_project_consistency.py --strict`, `scripts/check_jni_symbols.py`, `scripts/check_lock_policy.py`, модульных тестов и R8/ProGuard ожиданий при добавлении любого нового JNI-метода.

## Полный реестр — 13 функциональных направлений

### 1. Модель документа и тайлы

**Цель:** разреженные тайлы 256 × 256 RGBA8 с premultiplied alpha; экспериментальные тайлы 512 × 512; холсты до 32768 px (включая сценарий 8000 × 8000); ленивая загрузка; учёт лимитов ОЗУ; выгрузка редко используемых тайлов на диск; обработка границ без швов.

**Статус в исходном PDF:** частично — разреженные 256 × 256 тайлы и ленивая аллокация работают; полный учёт бюджета ОЗУ и выгрузка на диск остаются в работе.

### 2. Кисти и динамика

**Работает в исходном снимке:** круглая кисть и ластик с накоплением покрытия в `u16`.

**Целевой перечень:** карандаш, перо, специальное перо, маркер, аэрограф, акварель, масло, уголь, мелки, текстурные кисти, штампы, пиксельная кисть, чернильное перо и текстурные ластики; настройка интервала, угла, разброса, случайности размера/угла, затухания концов, стабилизации и текстуры зерна.

**Статус в исходном PDF:** частично — круглая кисть, ластик и live RGBA8-превью работают; остальные типы, текстуры и стабилизация запланированы.

### 3. Импорт кистей

**Цель:** импорт Photoshop `.abr` через SAF с ленивым чтением наконечников; импорт ibis Paint X из изображений/скриншотов QR-кодов; единая структура `Brush` и `BrushMapper` с отчётом о несовместимых параметрах; локальная библиотека с поиском, категориями, дублированием и тестовым холстом.

**Статус в исходном PDF:** не реализовано.

### 4. Ввод стилусом и пальцем

**Целевой перечень:** пакетная передача сэмплов через упорядоченную фоновую очередь; различение `TOOL_TYPE_STYLUS`, `TOOL_TYPE_ERASER` и пальца; кнопки `BUTTON_STYLUS_PRIMARY` / `BUTTON_STYLUS_SECONDARY`; исторические точки `MotionEvent`; настраиваемая кривая давления; наклон и ориентация; отмена случайных касаний ладонью через `ACTION_CANCEL` и `FLAG_CANCELED` (Android 13+).

**Статус в исходном PDF:** частично — пакетная отправка и интерполяция давления работают; кривые давления, наклон, кнопки и palm rejection остаются в планах.

### 5. Растровые инструменты и комиксы

**Цель:** smudge, размытие, пипетка, заливка, градиент; геометрические фигуры с предпросмотром до растеризации (линия, прямоугольник, эллипс, окружность, многоугольник); штамп; растровый текст из локальных TTF/OTF, горизонтальный и вертикальный; трансформация и свободное преобразование; манга-тоны, паттерны, рамки и разделение комиксных панелей.

**Статус в исходном PDF:** не реализовано, кроме базовой кисти, ластика и навигации.

### 6. Слои, маски и наложение

**Работает в исходном снимке:** создание, удаление, видимость и непрозрачность слоёв.

**Цель:** переименование, дублирование, изменение порядка, блокировка редактирования и прозрачности; обтравочные маски, слияние, отражение/поворот, импорт изображения в слой; минимум 20 математически проверенных режимов смешивания: Normal, Multiply, Screen, Overlay, Darken, Lighten, Add, Subtract, Difference, Exclusion, Color Dodge/Burn, Hard/Soft Light, Linear Burn/Light, Hue, Saturation, Color и Luminosity; неразрушающие корректирующие слои.

**Статус в исходном PDF:** частично — базовые операции работают; перестановка, маски и режимы смешивания запланированы.

### 7. Выделение и направляющие

**Цель:** маски выделения — прямоугольник, эллипс, свободное и многоугольное лассо, волшебная палочка, выделение по цвету, объединение/вычитание/пересечение, инверсия, растушёвка, сглаживание, копирование/вставка/трансформация внутри маски на границах тайлов. Направляющие: прямая, окружность, эллипс, концентрические, радиальные, симметрия и перспектива с привязкой штриха.

**Статус в исходном PDF:** не реализовано.

### 8. Фильтры и локальный апскейл

**Цель:** каталог не менее 60 отдельных фильтров: цвет/тон, уровни/кривые, градиентная карта, размытия с учётом соседних тайлов, резкость/контуры/рельеф, художественные эффекты, процедурные текстуры/облака/бумага и геометрические деформации; локальное повышение разрешения Nearest-Neighbor, Bilinear, Bicubic и Lanczos.

**Статус в исходном PDF:** не реализовано.

### 9. Векторный режим и SVG

**Цель:** редактируемое дерево объектов со стабильными ID — path, кривые Безье и узлы, rect, circle, ellipse, line, polyline, polygon, редактируемый text, group и логические слои; градиенты, обводки и маски; булевы операции union/intersect/subtract/XOR; импорт/экспорт SVG с сохранением нераспознанных элементов; растеризация и трассировка.

**Статус в исходном PDF:** частично — в модели документа предусмотрен только флаг режима, графа сцены нет.

### 10. Рендеринг и GPU (wgpu)

**Работает в исходном снимке:** CPU-композитор premultiplied RGBA8 и вывод на SurfaceView через прямой буфер.

**Цель:** подключение `wgpu` поверх `ANativeWindow` (Vulkan) с проверкой реального адаптера и паритетом ±1 на канал относительно CPU-эталона; корректное пересоздание ресурсов в `SurfaceHolder.Callback`.

**Статус в исходном PDF:** частично — CPU-вывод и SurfaceView работают; GPU-презентер на wgpu не подключён.

### 11. Формат .rpx, автосохранение и галерея

**Работает в исходном снимке:** экран галереи в памяти и генерация миниатюр видимых ячеек.

**Цель:** ZIP-контейнер `.rpx` с `manifest.json`, `preview.webp`, бинарными тайлами, векторным JSON, ресурсами, кадрами анимации и CRC32; защита от выхода за каталог и переполнений; рабочая копия с журналом изменений и отложенным автосохранением (около 3 с после действия, около 30 с периодически); диалог восстановления после сбоя; Room, DataStore, SAF через файловые дескрипторы, корзина на 30 дней, поиск/папки/сортировка; экспорт PNG, JPEG, WebP и SVG.

**Статус в исходном PDF:** частично — галерея в памяти и миниатюры работают; сохранение `.rpx`, Room, SAF-дескрипторы и файловый экспорт запланированы.

### 12. Анимация и таймлапс

**Цель:** покадровая растровая анимация (список кадров, таймлайн, FPS, длительность, onion skin, дублирование/удаление); экспорт GIF и MP4 без водяных знаков; запись процесса рисования с исключением слоёв через независимое свойство «Участвует в записи» и окно «Слои в записи» с шаблонами; пересчёт композиции и масок без изменения видимости оригинала; вырезание пауз и оценка размера ролика.

**Статус в исходном PDF:** не реализовано.

### 13. Настраиваемый HUD, горячие клавиши и жесты

**Работает в исходном снимке:** панель кисти, панель слоёв и двухпальцевые панорамирование/зум/поворот.

**Цель:** редактирование HUD (перетаскивание, закрепление у краёв, плавающие/складные/групповые панели, изменение размеров, готовые раскладки, профили Raster/Vector и ориентации, возврат после полного скрытия); единая шина команд для физических клавиатур (Ctrl/Shift/Alt/Meta, RU/EN), панели быстрых действий и мультитач-жестов.

**Статус в исходном PDF:** частично — базовые панели и жесты работают; редактор HUD и диспетчер клавиатуры не реализованы.

## Офлайн-зависимости и технические ограничения

Исходный документ задаёт три ограничения: строгая офлайн-работа без скрытых сетевых вызовов; допустимые открытые лицензии в `deny.toml` (преимущественно MIT, Apache-2.0, BSD-3-Clause, Unicode-3.0); Android 15+ с выравниванием нативных LOAD-сегментов по границе 16 KiB (`0x4000`).

### Предлагаемые библиотечные направления из PDF

- **Photoshop .abr:** `brushkit-abr` 0.15.2–0.15.3; PDF указывает чтение потоковых v1–v2 и блочных 8BIM v6/v7/v9/v10, отсутствие обращения к `std::fs`, отложенное декодирование `parse_abr_deferred` / `parse_abr_all_deferred_without_patterns`. В PDF отдельно отмечено, что лицензия и полный список зависимостей для части индексированной документации не отображались; перед добавлением в `Cargo.toml` требуется `cargo deny check` по всем транзитивным зависимостям.
- **QR ibis Paint X:** чистая Java-библиотека `com.google.zxing:core:3.5.3`. По техническим заметкам стороннего конвертера payload начинается с `IPBZ`, затем следует закрытый бинарный формат. Так как официальная спецификация не указана, документ предлагает сначала диагностический импорт (сигнатура, размер и сырой payload), а версии парсера поддерживать по реальным образцам.
- **SVG:** сочетание `usvg` 0.50.0 (Apache-2.0 OR MIT), `resvg` и `tiny-skia` 0.12.0 (BSD-3-Clause). PDF отмечает, что `usvg` нормализует базовые фигуры в пути и может отбрасывать неподдерживаемые теги, поэтому редактируемую сцену и неизвестные узлы нужно хранить в собственной `vector_document.rs`.
- **ZIP .rpx:** `zip` 9.9.0 (MIT, MSRV 1.89), с выключенными ненужными форматами сжатия и потоковой записью `ZipWriter::new_stream` через ограниченный канал. `project_io.rs` должна проверять traversal, размер распаковки и CRC32.
- **GIF/MP4:** `gif` 0.14.2 (MIT OR Apache-2.0); для MP4 — Android `MediaCodec` (`COLOR_FormatSurface`) + `MediaMuxer` с явным `presentationTimeUs` в микросекундах и `eglPresentationTimeANDROID` при EGL/GPU-рендере.
- **wgpu/16 KiB:** PDF указывает NDK r28 (28.2.13676358) как базу, выравнивающую LOAD-сегменты по `0x4000` по умолчанию. Для NDK r27 или старше документ приводит `-Wl,-z,max-page-size=16384` и `-Wl,-z,common-page-size=16384` для `aarch64-linux-android` и `x86_64-linux-android`; проверка через `llvm-readelf` и `zipalign -v -c -P 16 4`.

Это рекомендации исходного PDF, а не утверждение, что все эти зависимости уже добавлены в проект или прошли текущий аудит.

## Шесть рекомендуемых дополнений

1. **Диагностический оверлей рендера и ввода.** Показывать реальный бэкенд (CPU/GLES/wgpu AdapterInfo), размер страницы ОЗУ (4/16 KiB), объём кэша тайлов и сырые поля MotionEvent (`toolType`, `pressure`, `tilt`, `buttonState`, `FLAG_CANCELED`); встроить в настройки и debug HUD рядом с FPS.
2. **Гибкий маппер кнопок стилуса.** Автоопределение нажатия и переназначение на ластик, пипетку, руку или отмену. PDF отдельно предупреждает, что некоторые перья могут отправлять `TOOL_TYPE_ERASER`, а не `BUTTON_STYLUS_SECONDARY`.
3. **Троттлинг фоновых задач по ThermalStatus.** На больших холстах снижать частоту автосохранения, превью и таймлапса при перегреве, чтобы не задерживать активный штрих.
4. **Плавающее окно Reference View.** Держать референс поверх холста и брать цвет пипеткой, не добавляя лишний растровый слой и не вмешиваясь в таймлапс.
5. **Быстрая палитра недавних цветов и переключатель sRGB/Linear.** История недавно использованных цветов; sRGB остаётся значением по умолчанию, линейное смешивание — последующее расширение.
6. **Расширенный регрессионный CI-гейт.** Строгий Clippy (`-D warnings`), Android Lint, зафиксированный cargo-deny 0.20.x с проверкой `deny.toml` и периодические тесты паритета CPU vs wgpu.

## Приоритетная дорожная карта из исходного PDF

1. **Стабилизация CI.** Восстановить зелёные проверки; согласовать `check_r8_keep.py`, `check_jni_symbols.py`, ProGuard/R8 и тесты с актуальными `RustBridge` JNI-методами. Этот пункт отражает исторические #175–#180 и был superseded последующими успешными прогонами и PR #83.
2. **Учёт памяти и сброс тайлов на диск.** Завершить бюджет ОЗУ для документа, истории и композитора; выгружать неактивные тайлы; зафиксировать профили памяти на 8000 × 8000 с серией штрихов.
3. **Формат .rpx, Room/SAF и автосохранение.** Атомарная рабочая копия, журнал изменений, потоковая сборка `.rpx`, проверки путей/целостности, SAF-доступ по файловым дескрипторам, индекс галереи в Room и диалог восстановления после сбоя.
4. **Завершение растрового редактора.** 20+ режимов смешивания, перестановка и блокировка слоёв, обтравочные маски, `selection_mask.rs`, кривые давления с `FLAG_CANCELED`, расширенная библиотека кистей, 60+ фильтров с учётом границ тайлов, экспорт PNG/JPEG/WebP.
5. **Импорт кистей, HUD и горячие клавиши.** `brushkit-abr` с отложенным декодированием, `zxing:core:3.5.3`, единая модель Brush, единый слой команд `EditorCommand` для HUD, быстрых действий, клавиатуры и жестов.
6. **Покадровая анимация и таймлапс с исключением слоёв.** Свойство «Участвует в записи», отдельный композитинг/воспроизведение без изменения видимости слоёв холста и локальный экспорт GIF/MP4 через MediaCodec + MediaMuxer.
7. **Векторное ядро и опциональный wgpu.** Редактируемое дерево `vector_document.rs`; `usvg` для импорта/нормализации, `tiny-skia` для растеризации; затем wgpu поверх `ANativeWindow` только после подтверждения паритета с CPU на эмуляторе и физическом устройстве.

## Обновление после исходного PDF — текущее состояние репозитория

Последующие изменения не переписывают исторический снимок в PDF:
- PR #81 исправил Rust render build: используется `core_model::TileStore` re-export.
- PR #82 завершил редакторную белую страницу/селектор инструментов/FPS HUD.
- PR #83 добавил подготовительный/диагностический SurfaceView frame, ограниченные повторы при сбое, проверку полной непрозрачности кадра и обязательный для обычных PR/push Android emulator instrumentation.
- На `main` commit `31866f10f9d0209343e4ef03f462460e2c982188` Actions run #190 завершился успешно. Эмуляторный отчёт: **13 тестов, 0 ошибок, 0 пропусков, 9.448 с** (API 34 x86_64). 12 тестов `RustBridgeInstrumentedTest` и один `GalleryScreenTest`.
- Это доказывает успешность CI-эмулятора, но не заменяет проверку на Xiaomi Android 15 / API 35. Реальное устройство, стилус, задержки, поведение после поворота и возврата из background остаются пунктами acceptance.

Текущий статус этапов и подтверждённые реализации ведутся отдельно в [PROJECT_CONTEXT.md](PROJECT_CONTEXT.md), [STAGE2_PLAN.md](STAGE2_PLAN.md) и [VERIFICATION.md](VERIFICATION.md).

## Источники, приведённые в исходном PDF

1. Lib.rs — Images / Rust libraries: https://lib.rs/multimedia/images
2. brushkit-abr — Docs.rs: https://docs.rs/brushkit-abr
3. brushkit-abr — Reader for Adobe Photoshop .abr brush files: https://registry.bitbison.io/cargo/brushkit-abr
4. Didomi Android SDK versions: https://developers.didomi.io/cmp/mobile-sdk/android/versions
5. Google's official ZXing library: https://medium.com/techzenith/googles-official-zxing-library-360bb1ed17d1
6. pdf_barcode_decoder: https://pub.dev/documentation/pdf_barcode_decoder/latest/
7. Android Trust SDK Release Notes: https://docs.trustx.com/trust/android-trust-sdk-release-notes
8. brush_converter notes: https://github.com/VarunVF/brush_converter/blob/main/notes.md
9. usvg source: https://crates.io/crates/usvg/0.45.1/code
10. usvg package mirror: https://crates.xuanwu.openatom.cn/crate/usvg
11. resvg: https://crates.io/crates/resvg
12. tiny-skia versions: https://crates.io/crates/tiny-skia/versions
13. tiny_skia docs: https://docs.rs/tiny-skia/
14. tiny-skia 0.12.0: https://docs.rs/crate/tiny-skia/latest
15. zip crate: https://crates.io/crates/zip
16. gif crate: https://crates.io/crates/gif
17. Android MediaCodec / MP4 discussion: https://stackoverflow.com/questions/79140242/android-mediacodec-decode-data-to-surface-and-save-to-mp4
18. Create Video From Images — Time-lapse on Android: https://sisik.eu/blog/android/media/images-to-video
19. Android MediaCodec reference: https://bigflake.com/mediacodec/
20. ProGPU Android notes: https://github.com/wieslawsoltes/ProGPU/blob/main/docs/android.md
21. wgpu-example README: https://github.com/matthewjberger/wgpu-example/blob/main/README.md
22. wgpu-hal 27.0.4: https://crates.io/crates/wgpu-hal/27.0.4
23. Wacom One Pen buttons on Android: https://www.mindboardapps.com/posts/using-wacom-one-pen-on-android/
24. Android stylus palm rejection: https://developer.android.com/develop/adaptive-apps/cookbook/stylus-palm-rejection

🐾


## Дополнение к реестру — проверенное состояние после PR #87–#92 (2026-12-07)

### Общий бюджет тайлов

PR #87 добавил общий Engine-owned лимит **512 MiB уникальных живых RGBA8 tile payloads** для всех документов/слоёв одного Engine. Каждый физический тайл учитывается один раз через RAII lease у `Arc<TileAllocation>`; shared COW/history snapshots удерживают ту же резервацию. Новая аллокация или COW-копия резервирует место до изменения пикселей; при отказе операция возвращает typed `ResourceLimit`, а активный preview откатывается.

Три разных лимита нельзя складывать в один «общий размер памяти»:

- **512 MiB** — уникальные RGBA8 tile payloads Engine-wide.
- **64 MiB** — резерв активного штриха (coverage/preview) на один stroke.
- **256 MiB** — undo/redo history budget с FIFO eviction.

Это не полный RSS cap. Вне 512 MiB остаются HashMap/Arc и allocator overhead, часть метаданных истории, render workspaces/cache, JNI direct buffers и Android Bitmaps. Глобальный auxiliary-memory manager, давление памяти, eviction/spill тайлов и crash-safe восстановление остаются незавершёнными задачами Stage 2.8.

### Реальный путь SurfaceView и PixelCopy

PR #91 устраняет lifecycle race: `DisposableEffect` не должен зависеть от nullable значений, присваиваемых внутри `AndroidView.factory`. При смене `canvasView`/`inputDispatcher` с null на реальные экземпляры старый keyed effect мог немедленно вызвать `onDispose` и уничтожить новый SurfaceView до первого кадра. Стабильный cleanup effect + `rememberUpdatedState` выполняет освобождение только при уходе с EditorScreen.

PR #92 использует `Instrumentation.runOnMainSync` для `getLocationOnScreen()`, чтобы PixelCopy не читал координаты до завершения UI callback.

Критерий приёмки остаётся неизменным: тест проходит Welcome → Gallery → Editor, дожидается опубликованного Rust кадра, проверяет Surface буфер через PixelCopy и фактический экран через UiAutomation/SurfaceFlinger. Результат компиляции теста или успешный JNI буфер отдельно не доказывают, что пользователь увидит изображение.

На момент обновления документации Actions #207 (PR #91) и #208 (PR #92) ещё выполнялись. Rust host tests / Android-target checks и bootstrap/supply-chain были зелёными; Android PixelCopy outcome оставался ожидаемым. Physical-device acceptance на Xiaomi Android 15/API 35 также остаётся обязательной.

### Статус оригинального PDF

Исходный файл: `Свод Функций Wolf Paint DZ.pdf`, 219 002 байта, 13 страниц, SHA-256 `012c52f661f00f91b18a149ee4d43cd99fd58fcb5a01bde8a3ef5a20e4d8e553`. В репозитории находится эта полная поисковая Markdown-версия; бинарный PDF пока не включён в Git tree. Markdown не является заменой оригинальному PDF.

## Проверенное обновление текущей реализации после PR #108–#114 (2026-12-07)

Этот раздел дополняет исторический снимок исходного PDF. Он показывает функции, реально находящиеся в main на commit 35b496617896c6a1d8fcb6755a3f262c9444a88a; исторические статусы исходного документа не переписываются.

### Что теперь реализовано поверх исходного снимка

- **Надёжность рендера:** PR #108 исправил Android instrumentation; Actions #242 прошёл полный эмуляторный маршрут Welcome → Gallery → Editor, дождался первого Rust-кадра и проверил PixelCopy буфер и фактический display capture. Проверка на физическом Android 15 остаётся обязательной.
- **Ввод:** PR #109 заставляет Rust отменить незавершённый предыдущий штрих перед новым StrokeBegin. PR #110 не принимает ввод до создания стартового слоя.
- **Слои:** PR #111 добавляет переименование и изменение порядка слоёв на всех уровнях Rust → Engine → JNI → Kotlin → Compose. IDs остаются стабильными. Произвольный лимит 256 слоёв удалён; контейнеры резервируют память через fallible API. Есть Rust-тест для 300 слоёв. Дублирование, блокировка, слияние, clipping, masks и blending modes ещё не реализованы.
- **Память:** PR #112 добавляет Engine-wide 128 MiB reservation budget для временных данных активных штрихов. Это отдельная категория наряду с 512 MiB для уникальных RGBA8 tile payloads, 64 MiB на один штрих и 256 MiB истории на сессию. Ни один из этих лимитов не равен полному RSS процесса.
- **Интерфейс:** PR #113/#114 добавляют компактную панель инструментов вдоль холста с 48 dp touch targets. Сейчас на ней только два подключённых действия: Brush и Eraser. Заливка, smudge, eyedropper, selection, shapes, text и vector mode не должны считаться доступными инструментами.

### CI: актуальное состояние при аудите

- Actions #242 — успешно: production SurfaceView/PixelCopy emulator route после PR #108.
- Actions #258 на текущем main завершился ошибкой в двух компиляторах: Rust E0308 в новом тесте слоёв (u64 вместо LayerId) и Kotlin padding(start, vertical) в EditorScreen.kt.
- PR #118 содержит оба исправления. Его полный CI ещё должен завершиться, прежде чем main можно считать зелёным.
- Физический Android 15 acceptance остаётся отдельной проверкой.

### Что по-прежнему не реализовано из ТЗ владельца

Сохранение .rpx, autosave/recovery, файловый экспорт, editable vector graph/SVG, selection masks, layer lock/duplicate/merge, 20+ blend modes, 60+ filters, полный brush library, реальные ibis Paint QR и Photoshop ABR parsers, customizable HUD/profiles, configurable keyboard shortcuts, gesture remapping, animation, таймлапс с независимым recording participation property и MP4/GIF export. Наличие этих пунктов в каталоге — это сохранение требований, а не заявление о готовности.


## Актуальный снимок реализации — 2026-12-09 (main 9604cd8)

Этот addendum supersedes технически устаревшие статусы исходного PDF и предыдущих обновлений каталога. Исторические требования выше сохранены без переписывания.

- **Pure Rust Android:** system `android.app.NativeActivity`, Winit/NDK event loop, egui/eframe, Rust-owned document/session/rendering; tracked source tree zero Java/Kotlin, no custom Activity, no Gradle app or core-ffi.
- **Мобильный интерфейс:** верхняя панель помещается в безопасную область NativeActivity; если нативная область временно сообщает full-window/empty bounds, применяется ограниченный fallback. На телефоне размер и непрозрачность кисти находятся в узкой вертикальной боковой панели, закреплённой за выбранным краем и перемещаемой только по вертикали (PR #632/#634). Автоматические UI-геометрические тесты прошли; физическая проверка на телефоне остаётся открытой.
- **Растровые слои:** add/remove/select/rename/reorder/visibility/opacity/lock/duplicate работают через Rust runtime. Merge Down подключён в меню слоёв; операция композитит верхний слой в нижний как одно Undo/Redo-действие. История сохраняет/восстанавливает видимость и opacity нижнего слоя; регрессионные тесты PR #638 проверяют Undo и Redo.
- **Проекты и восстановление (Stage 5):** RPX v1 save/open, ограниченная проверка архива/CRC, transactional open, atomic replace, app-private canonical projects, debounced RPX autosave snapshots и append-only checksummed WAL. WAL привязан к точному checkpoint; незавершённый хвост обрезается до последней commit-границы, полная повреждённая транзакция отвергается. Host tests проверяют round-trip, corrupt archive, atomic replacement, WAL replay, torn header/payload/footer, restart recovery до autosave debounce и fallback после corrupt WAL/autosave.
- **Файлы на Android:** egui browser открывает app-private и только те shared-storage folders/files, которые доступны приложению при scoped storage. Изображения ограниченно стадируются в app-private path, декодируются через Android BitmapFactory/Rust JNI, затем проходят Rust-owned transform preview и transactional Apply. RPX экспортируется в MediaStore Downloads; flattened PNG/JPEG/lossless WebP — в MediaStore Pictures с bounded streaming, pending-row publication и cleanup при ошибках. Произвольные сторонние RPX в Documents/Downloads могут быть недоступны без соответствующего доступа; all-files permission не запрашивается.
- **Проверка сборки:** PR #638 exact-head run [#48298062367](https://github.com/WolfCody/Wolf-Paint-DZ/actions/runs/48298062367) прошёл полный ARM64 release APK pipeline, включая host fmt/tests/strict Clippy, SDK/NDK, zero-Java/offline, manifest, DEX-free, ELF/ZIP 16 KiB alignment и artifact upload. Physical Android acceptance не выполнялся этим workflow.
- **Оставшиеся ограничения:** физическая проверка storage provider/permission-denied paths, MediaStore interruption/cleanup, process kill during save/export, restart recovery, repeated open/save/export, rotation/resume, IME/cutouts, stylus calibration/palm rejection and perceived latency; selection/clipping masks, advanced blend modes, custom texture-tip import and ibisPaint/ABR brush import; editable vector/SVG and animation.

Do not mark Stage 5 device-accepted from host tests or APK packaging alone.
